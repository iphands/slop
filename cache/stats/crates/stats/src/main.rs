//! pkgcache-stats: reads nginx's TSV access log, aggregates into SQLite, and
//! serves a dashboard.
//!
//! Two modes:
//!
//! ```text
//! pkgcache-stats --once    ingest whatever is available, print a summary, exit
//! pkgcache-stats           the tick loop (Plan 04 adds the HTTP server)
//! ```
//!
//! `--once` is not scaffolding. "Did the reader actually see this line?" is a
//! question worth being able to answer for the life of the service, and it is
//! what makes the strongest verification in this project possible: summing the
//! same log file two ways, by `sqlite3` and by `awk`, and requiring the answers
//! to match to the byte.

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

pub mod api;
pub mod config;
pub mod db;
pub mod prune;
pub mod snapshot;
pub mod tail;

/// Current unix time in seconds. One call site, so tests and the DB layer agree.
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let once = std::env::args().any(|a| a == "--once");
    let cfg = config::Config::from_env();

    std::fs::create_dir_all(&cfg.data_dir)
        .with_context(|| format!("create data dir {}", cfg.data_dir.display()))?;

    // Single-writer, before anything touches the database.
    let _lock = tail::acquire_writer_lock(&cfg.lock_path())?;

    let mut conn = db::open(&cfg.db_path(), cfg.wal)?;
    tracing::info!(
        logs = %cfg.logs_dir.display(),
        db = %cfg.db_path().display(),
        "pkgcache-stats starting"
    );

    if once {
        let report = tail::tick(&mut conn, &cfg.logs_dir)?;
        print_summary(&conn, &report)?;
        return Ok(());
    }

    run_loop(conn, cfg)
}

/// Build the initial snapshot so the API has something to serve immediately.
fn initial_snapshot(
    conn: &rusqlite::Connection,
    disk: Option<snapshot::CacheDisk>,
) -> api::Rendered {
    let ing = snapshot::Ingest {
        last_tick_at: now_secs(),
        logs_readable: true,
        ..Default::default()
    };
    let p = snapshot::build(conn, now_secs(), ing, disk)
        .unwrap_or_else(|e| panic!("initial snapshot: {e:#}"));
    api::Rendered::build(&p)
}

/// The tick loop: ingest every `tick_seconds`, prune hourly, exit cleanly.
#[tokio::main(flavor = "current_thread")]
async fn run_loop(conn: rusqlite::Connection, cfg: config::Config) -> Result<()> {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(cfg.tick_seconds));
    // House convention (qctrl sets this on every interval): after a slow tick,
    // delay rather than firing a burst to "catch up".
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let mut gauge = snapshot::DiskGauge::new(std::time::Duration::from_secs(cfg.disk_scan_seconds));
    let disk = gauge.read(cfg.cache_dir.as_deref());
    let snap = api::Snapshot::new(initial_snapshot(&conn, disk));

    // The HTTP server shares the snapshot cell and gets its own connection for
    // the on-demand drilldown, so it never blocks the ingest writer.
    let http_conn = db::open(&cfg.db_path(), cfg.wal)?;
    let state = api::AppState {
        snapshot: snap.clone(),
        db: std::sync::Arc::new(std::sync::Mutex::new(http_conn)),
    };
    let bind = cfg.bind.clone();
    tokio::spawn(async move {
        match tokio::net::TcpListener::bind(&bind).await {
            Ok(l) => {
                tracing::info!(%bind, "dashboard listening");
                if let Err(e) = axum::serve(l, api::router(state)).await {
                    tracing::error!("http server stopped: {e}");
                }
            }
            Err(e) => tracing::error!(%bind, "cannot bind: {e}"),
        }
    });

    let mut last_readable = true;
    let mut last_prune = 0i64;
    let mut shutdown = std::pin::pin!(shutdown_signal());

    // The writer connection is shared with the blocking task below. Poison
    // recovery (`into_inner`) is safe BECAUSE of the transaction invariant:
    // commit_batch commits aggregates + checkpoints in ONE transaction, and
    // prune::run's non-transactional steps (file removal, checkpoint deletes)
    // are one-sided cleanup whose interruption is repaired by the next pass's
    // orphan sweep. A panic anywhere in the closure leaves offsets and
    // aggregates never disagreeing, and the next tick retries from a
    // consistent state.
    let conn = std::sync::Arc::new(std::sync::Mutex::new(conn));

    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = &mut shutdown => {
                // select! only cancels at an await point. A shutdown arriving
                // DURING the blocking phase below is not observed until that
                // phase completes and the loop returns here — deliberately:
                // we wait for the in-flight tick rather than exit while a
                // writer is mid-flight. Its transaction commits or rolls back
                // atomically either way, and dropping a JoinHandle does NOT
                // cancel a spawn_blocking task, so an explicit return here
                // cannot orphan a half-finished write.
                tracing::info!("shutdown signal received; exiting cleanly");
                return Ok(());
            }
        }

        // All ingest I/O — bounded reads + synchronous=FULL fsyncs, the
        // snapshot's table scans, the occasional cache walk, and the hourly prune —
        // runs on the blocking pool, NOT on this current_thread runtime:
        // inline, a slow tick starved the HTTP task and could push
        // last_tick_at past healthz's staleness window (false 503 from a
        // healthy ingest). Only ONE such task exists at a time: each iteration
        // awaits its handle before spawning the next (MissedTickBehavior::Delay
        // keeps the interval from piling up, and the writer lock must never be
        // contended anyway).
        let work = conn.clone();
        let cfg2 = cfg.clone();
        let snap2 = snap.clone();
        let mut gauge2 = gauge.clone();
        let handle = tokio::task::spawn_blocking(move || {
            let mut guard = work.lock().unwrap_or_else(|e| e.into_inner());
            let (mut readable, mut prune_at) = (last_readable, last_prune);
            match tail::tick(&mut guard, &cfg2.logs_dir) {
                Ok(r) => {
                    readable = r.logs_readable;
                    if r.lines > 0 || r.parse_errors > 0 {
                        tracing::info!(
                            lines = r.lines,
                            parse_errors = r.parse_errors,
                            files = r.files_advanced,
                            bytes = r.bytes_read,
                            "ingested"
                        );
                    }
                }
                // A failed tick must not kill the loop: the next one retries
                // from the same offsets, because nothing was committed.
                Err(e) => tracing::error!("ingest tick failed: {e:#}"),
            }

            // Rebuild UNCONDITIONALLY, even when nothing was ingested: otherwise
            // an idle cache freezes the rolling 24h window where traffic stopped.
            let ing = snapshot::Ingest {
                last_tick_at: now_secs(),
                lag_seconds: 0,
                files_tracked: db::tracked_filenames(&guard).map(|v| v.len()).unwrap_or(0),
                lines_ingested: db::total(&guard, "lines_ingested").unwrap_or(0),
                parse_errors: db::total(&guard, "parse_errors").unwrap_or(0),
                logs_readable: readable,
                db_bytes: db::db_bytes(&cfg2.db_path()),
            };
            let disk = gauge2.read(cfg2.cache_dir.as_deref());
            match snapshot::build(&guard, now_secs(), ing, disk) {
                Ok(p) => snap2.store(api::Rendered::build(&p)),
                Err(e) => tracing::error!("snapshot rebuild failed: {e:#}"),
            }

            let now = now_secs();
            if now - prune_at >= 3600 {
                prune_at = now;
                match prune::run(
                    &mut guard,
                    &cfg2.logs_dir,
                    now,
                    cfg2.log_retention_days,
                    cfg2.db_retention_days,
                ) {
                    Ok(r)
                        if r.logs_deleted > 0 || r.hour_rows_deleted > 0 || r.path_rows_deleted > 0 =>
                    {
                        tracing::info!(?r, "retention pass");
                    }
                    Ok(_) => {}
                    Err(e) => tracing::error!("prune failed: {e:#}"),
                }
            }
            (readable, prune_at, gauge2)
        });

        match handle.await {
            Ok((r, p, g)) => {
                last_readable = r;
                last_prune = p;
                gauge = g;
            }
            // A panicking closure is reported here; the poison recovery above
            // makes the next tick safe to run.
            Err(e) => tracing::error!("ingest task died: {e}"),
        }
    }
}

/// Resolve on SIGTERM (container stop) or SIGINT (Ctrl-C).
async fn shutdown_signal() {
    use tokio::signal::unix::{signal, SignalKind};
    let mut term = match signal(SignalKind::terminate()) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("cannot install SIGTERM handler: {e}");
            return std::future::pending().await;
        }
    };
    let mut int = match signal(SignalKind::interrupt()) {
        Ok(s) => s,
        Err(_) => return std::future::pending().await,
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv()  => {}
    }
}

/// Human-readable summary of a `--once` run, plus the lifetime totals.
///
/// Printed to stdout (not the tracing log) so it can be piped and diffed.
fn print_summary(conn: &rusqlite::Connection, r: &tail::TickReport) -> Result<()> {
    println!("files seen       {}", r.files_seen);
    println!("files advanced   {}", r.files_advanced);
    println!("bytes read       {}", r.bytes_read);
    println!("lines ingested   {}", r.lines);
    println!("parse errors     {}", r.parse_errors);
    println!("logs readable    {}", r.logs_readable);
    println!("--- lifetime totals ---");
    for k in db::TOTAL_KEYS {
        println!("{k:<24} {}", db::total(conn, k)?);
    }
    if !r.logs_readable {
        // Loud, because the alternative symptom is a dashboard of silent zeros.
        eprintln!(
            "\nWARNING: the log directory could not be read. nginx and this \
             service must run as the same uid:gid, launched the same way."
        );
    }
    Ok(())
}

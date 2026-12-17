# Distilled — confirmed facts for glass

Compact, confirmed learnings: formats, protocols, tool/library behavior, measured limits. Read
before new work; add an entry whenever something is confirmed — **above the `## Open Questions`
section**, which always stays last. Keep it dense.

**Provenance discipline:** every entry carries a tag — `[SOURCE]` (upstream code, cite
`path:line`), `[DOC]` (documentation), `[REPO]` (this repo's own code/config), `[LIVE YYYY-MM-DD]`
(observed on a running system). **Do not upgrade a tag without doing the work.**

<!-- Entry shape:

## <Topic — the rule in one line> [TAG][TAG]

- The fact, stated so it can be checked.
- The evidence: command + verbatim output, or `path:line`.
- What it means for this project.
-->

## AF_UNIX SEQPACKET fan-out: a stalled reader absorbs 278 v1 packets, then the sender gets EAGAIN [LIVE 2026-12-16][REPO]

- With default socket buffers on the dev box (M2 Air, Asahi kernel), a client that never reads takes
  **278** 128-byte packets before `send(MSG_DONTWAIT)` returns `EAGAIN` — identical in 3/3 runs of
  `cargo test -p glassd --test ipc stalled -- --nocapture`. At 120 Hz that is ~2.3 s of buffering.
  (Likely set by per-skb truesize against the default `wmem`, not by 278×128 bytes — an inference,
  not measured.)
- A send to a peer that closed fails immediately (`EPIPE`); `MSG_NOSIGNAL` keeps it from raising
  SIGPIPE. Test: `disconnected_client_is_removed_without_sigpipe`.
- Single `Server::publish` with one stalled + one live client: max 34–233 µs (debug build, 3 runs)
  — never blocks. The live client got 20 000/20 000.
- Meaning: a stuck client costs nothing but its own freshness; but a client that stops reading for
  >2 s and then resumes reads **stale** packets first — `Subscriber::latest()` drains to the newest
  for exactly this reason.

## Local socket latency baseline: publish→recv p50 ~25–30 µs, p99 0.25–0.5 ms [LIVE 2026-12-16]

- Release `glassd --fake` (120 Hz) → `glass-cat --count 1200 --stats`, 3 runs:
  p50 23.8 / 30.5 / 30.1 µs, p99 247.9 / 490.4 / 444.7 µs, max 3.6–4.5 ms
  (Plan 01 tracker Evidence; `captures/glasscat_2026-12-16_fake120_*.txt`, gitignored).
- The tail is the *client's* wake-up under desktop load (unpinned, non-RT); it is not on the
  tracker's hot path because sends never block. Compare against this before blaming the socket.

## Cargo build scripts run with cwd = the package directory [LIVE 2026-12-16][REPO]

- `crates/glassd/build.rs` running `git status -- ..` saw only `crates/`, not `glass/`; the SHA
  banner missed `-dirty` for edits elsewhere. Name paths from `env!("CARGO_MANIFEST_DIR")`.

---

## Open Questions

<!-- Things we believe but have not confirmed. Check here before trusting a related assumption;
     move an item up (with its tag) once it is confirmed, or into pitfalls.md if it bit. -->

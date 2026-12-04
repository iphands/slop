//! Connection state machine + async driver.
//!
//! [`Conn`] is a synchronous FSM over the Q2 connect handshake — driven by injected
//! datagrams so the whole handshake can be unit-tested without a socket. [`run`] is the
//! thin tokio wrapper that wires a [`tokio::net::UdpSocket`] and a keep-alive timer to
//! the FSM (live-server verification is Plan 03 T8).
//!
//! Handshake (`cl_network.c`, `sv_conless.c`):
//! `getchallenge` → `challenge N p=34` → `connect <34> <qport> <N> "<userinfo>"` →
//! `client_connect` → (netchan up) reliable `clc_stringcmd "new"` → `svc_serverdata` →
//! reliable `clc_stringcmd "begin <servercount>"` → active.

use std::net::SocketAddr;
use std::time::Duration;

use bytes::Bytes;
use q2proto::{
    build_clc_move, is_oob, oob_payload, parse_frame, tokenize, write_oob, Baselines, ClcOp, Frame,
    FrameRing, Reader, SvcOp, Usercmd, Writer, PROTOCOL_VERSION,
};
use tokio::net::UdpSocket;
use tokio::time;

use crate::parse::{parse_message, ConfigStrings, ServerData, SvcEvent, CS_MODELS, MAX_MODELS};
use crate::{Netchan, Userinfo};

/// Max `svc_print` lines buffered between ticks (oldest dropped past this).
const PRINT_BUFFER_CAP: usize = 128;

/// A buffered `svc_print` line with its severity level (`q2proto::PRINT_*`).
/// The level is part of the wire event (`parse.rs` decodes it) and must survive
/// buffering: consumers gate on it — every Q2 death message rides PRINT_MEDIUM
/// (`game/player/client.c:495,586,608`) while join/leave broadcasts are
/// PRINT_HIGH (`client.c:1749,2023`) and must not be read as deaths.
#[derive(Debug)]
pub struct PrintMsg {
    pub level: u8,
    pub text: String,
}

/// Copies of `clc_stringcmd "disconnect"` sent by [`Conn::disconnect`], each as its
/// own netchan transmit (thus its own sequence). Vendor sends three
/// (`cl_network.c:331-337`); UDP gives no delivery guarantee, and the server stops
/// reading the moment the command lands, so this is loss hedging, not a broadcast.
const DISCONNECT_TRANSMITS: usize = 3;

/// Connection lifecycle states (ports the `ca_*` enum, `client/header/client.h:194`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnState {
    /// Not talking to a server.
    Disconnected,
    /// Sending getchallenge/connect requests.
    Connecting,
    /// Netchan established, waiting for svc_serverdata.
    Connected,
    /// Spawned into the level.
    Active,
    /// The server refused the connect handshake (e.g. `Server is full.`,
    /// `Bad challenge.`). Terminal — the reason is in [`Conn::reject_reason`].
    Rejected,
}

/// A synchronous connection FSM. Methods return an optional datagram to send back.
pub struct Conn {
    pub addr: SocketAddr,
    pub userinfo: Userinfo,
    pub qport: u16,
    pub state: ConnState,

    challenge: i32,
    netchan: Option<Netchan>,
    configstrings: ConfigStrings,
    /// Monotonic counter, bumped by [`Conn::write_configstring`] and
    /// [`Conn::reset_configstrings`] — the ONLY two mutators of `configstrings`.
    /// A caller may memoize a clone of the table against this (`if conn.cs_revision()
    /// != cached_rev { clone }`) and skip the re-clone whenever the number is
    /// unchanged, which is every steady-state tick. Per-`Conn`, NOT process-global:
    /// the counter guards this connection's data, so a peer's configstring must not
    /// invalidate our cache; and it lives on `Conn`, not `ConfigStrings`, so a level
    /// change (`configstrings = default()`, revision-0 content) still climbs the
    /// counter and a cached table can never false-match the new level's.
    cs_revision: u64,
    /// Second counter, bumped ONLY when a write lands in the model configstring
    /// range `CS_MODELS..CS_MODELS + MAX_MODELS`. Same bump-on-reset discipline as
    /// [`Conn::cs_revision`].
    ///
    /// Correctness does NOT rest on how often the range is written: the predicate is
    /// content-agnostic, so *any* in-range write invalidates, on any game DLL — even a
    /// mod calling `gi.modelindex` mid-match, which is reachable because that import is
    /// unwrapped (`sv_game.c:481`). Staleness is therefore impossible by construction.
    /// What the observation below bounds is only how often we REBUILD, which is why a
    /// second counter is worth having at all: the model range is populated at level
    /// load — `SV_SpawnServer` writes the bsp + inline models (`sv_init.c:316,331`) and
    /// `SV_ModelIndex` (`sv_init.c:133`) fills the rest as entities precache. The
    /// configstrings that DO churn mid-match — `CS_PLAYERSKINS` re-broadcast on every
    /// spawn/respawn (`ClientUserinfoChanged`, `client.c:1870`) and `CS_LIGHTS` when a
    /// mover toggles its style (`g_misc.c:761`) — are all OUTSIDE the range. Keying the
    /// cache on the shared `cs_revision` would rebuild on every respawn across a 32-bot
    /// server to reproduce a byte-identical table; `model_revision` moves once per level
    /// LOAD (which repeats within one map on `map_restart`, also correct — the stale
    /// table dies there too). (An earlier draft blamed `CS_ITEMS` item pickups — wrong:
    /// `g_items.c:1163` sets the `STAT_PICKUP_STRING` *stat*, and `CS_ITEMS` itself is
    /// written only once by `SetItemNames` at worldspawn.)
    model_revision: u64,
    pub serverdata: Option<ServerData>,
    ring: FrameRing,
    /// The level's spawn baselines, the delta source for entities new to a frame
    /// (`sv_entities.c:108-113`). Filled from `svc_spawnbaseline` in [`Conn::on_payload`],
    /// cleared by [`Conn::reset_level_state`] and on every `svc_serverdata` — the parity
    /// point is `CL_ParseServerData` → `CL_ClearState` → `CL_ClearEntities`
    /// (`cl_parse.c:899`, `cl_main.c:394-405`), which frees `cl_entities` and with it
    /// every baseline. Cleared on `ServerData` and not only on a level reset because it
    /// is the recovery that stops level N's baselines poisoning level N+1's frames if a
    /// `reconnect` stufftext is ever missed.
    baselines: Baselines,
    /// Most recently decoded server frame (our state + visible world).
    pub frame: Option<Frame>,
    begin_queued: bool,
    /// Accumulated `svc_print` lines (obituaries, chat, MOTD) since the last
    /// [`Conn::drain_prints`], each kept with its severity level. Capped so a
    /// print burst can't grow unbounded.
    prints: Vec<PrintMsg>,
    /// Server's rejection message when [`ConnState::Rejected`] (e.g. `Server is full.`).
    /// `None` until a pre-netchan OOB `print` classifies the handshake as refused.
    pub reject_reason: Option<String>,
    /// A soft map change requested a re-handshake (`stufftext "reconnect"`) and the
    /// reliable `"new"` has not been sent yet — the caller paces [`Conn::send_new`].
    new_pending: bool,
    /// The last three cmds we put on the wire, `[oldest, mid, newest]`, shifted one
    /// per transmitted packet. A real client sends a 3-cmd window in every `clc_move`
    /// (`cl_input.c:807-819`, slots `seq-2, seq-1, seq`) so the server can REPLAY the
    /// cmds in the packets we lost: `sv_user.c:727-750` runs `oldest`/`oldcmd` only
    /// when `netchan.dropped > 0`, and `newcmd` always. Sending the same cmd three
    /// times therefore wastes the window — a recovered slot replays our CURRENT intent
    /// instead of the one the server never got. One push per transmitted packet,
    /// always, so `Δoutgoing_sequence == Δwindow pushes`.
    ///
    /// Vendor's ring is `CMD_BACKUP` 256 deep (`client.h:31`) because client-side
    /// prediction re-applies every cmd since the acked frame (`cl_prediction.c:279`).
    /// qbots runs no prediction — the server frame is the truth — so 3 is exactly the
    /// depth the server consumes.
    cmd_window: [Usercmd; 3],
}

impl Conn {
    /// A new connection that has not yet started the handshake.
    pub fn new(addr: SocketAddr, name: &str, qport: u16) -> Self {
        Self {
            addr,
            userinfo: Userinfo::new(name),
            qport,
            state: ConnState::Disconnected,
            challenge: 0,
            netchan: None,
            configstrings: ConfigStrings::default(),
            cs_revision: 0,
            model_revision: 0,
            serverdata: None,
            ring: FrameRing::new(),
            baselines: Baselines::new(),
            frame: None,
            begin_queued: false,
            prints: Vec::new(),
            cmd_window: [Usercmd::default(); 3],
            reject_reason: None,
            new_pending: false,
        }
    }

    /// Begin the handshake: emit the `getchallenge` OOB packet and enter Connecting.
    pub fn start(&mut self) -> Option<Bytes> {
        self.state = ConnState::Connecting;
        Some(oob_line("getchallenge\n"))
    }

    /// Handle a received datagram (OOB or in-band). Returns any packet to send back.
    pub fn on_recv(&mut self, packet: &[u8]) -> Option<Bytes> {
        if is_oob(packet) {
            return self.on_oob(oob_payload(packet).unwrap_or(&[]));
        }
        // Peek at the reliable bit (bit 31 of w1 in LE = MSB of byte 3) before process
        // consumes the packet's sequence state. See netchan.rs wire-format comment.
        let has_reliable = packet.len() >= 4 && (packet[3] >> 7) != 0;
        // In-band netchan packet — let the channel validate + strip the header.
        let netchan = self.netchan.as_mut()?;
        let payload = netchan.process(packet)?;
        // netchan.process borrows &mut self.netchan; we must finish that borrow before
        // touching self again, so parse out of a local reader over the payload slice.
        // Reconnect is the only on_payload case that returns a packet (getchallenge OOB).
        let oob_reply = self.on_payload(payload);
        if oob_reply.is_some() {
            return oob_reply;
        }
        // Until the server has us SPAWNED, ACK server reliables immediately: YamagiQ2
        // drives the handshake via reliable "cmd configstrings N K" / "cmd baselines" /
        // "precache" stufftexts, and the reply (the next stringcmd) is what moves it
        // forward. This is vendor's ca_connected path (`cl_input.c:757-761`: a
        // header-only transmit whenever a reliable is queued) — the only state in which
        // a real client sends a packet with no `clc_move` in it. NOTE the gate is
        // `spawned()`, NOT `state != Active`: `ConnState::Active` is set on
        // `svc_serverdata`, i.e. at the START of that pull (see `spawned` doc). Gating
        // on the state name starved the pull under a 24-bot join and the server dropped
        // 10 of them while still cs_connected (8e4546290, corrected here).
        //
        // Once frames arrive, do NOT: the next tick's `clc_move` (≤100 ms away) carries
        // the ack in its header, exactly as vendor's ca_active path does. A header-only
        // packet here would consume an outgoing sequence with no real cmd behind it;
        // if the server then missed that packet it would count a drop and REPLAY the
        // window's filler slot as a genuine cmd (`sv_user.c:744`) — a tick of movement
        // executed twice. The delay is safe: `Netchan_NeedReliable` only resends a
        // reliable when the client has acked a LATER sequence without the toggle, and
        // our next move acks this sequence with the toggle in the same header.
        if has_reliable && !self.spawned() {
            // ACK + flush any queued stringcmds. No clc_move in this packet, so the
            // window REPEATS its newest slot (transmit_payload) rather than punching a
            // hole a later loss-recovery replay would read as a stand-still cmd.
            self.transmit_payload(Vec::new(), None)
        } else {
            None
        }
    }

    /// Vendor's `ca_active`: the server has run our `begin`, we are `cs_spawned` there,
    /// and it is sending us frames. This is NOT [`ConnState::Active`] — that state is
    /// entered on `svc_serverdata`, which is the *start* of the reliable configstring /
    /// baseline pull, while the server still holds us in `cs_connected`. The reference
    /// client draws the same line at the first parsed frame (`cl_parse.c`,
    /// `CL_ParseFrame` flips `cls.state = ca_active`), and [`Conn::reset_level_state`]
    /// clears `frame` on a level change so a soft map change drops back below it.
    fn spawned(&self) -> bool {
        self.state == ConnState::Active && self.frame.is_some()
    }

    fn on_oob(&mut self, payload: &[u8]) -> Option<Bytes> {
        let line = std::str::from_utf8(payload).unwrap_or("");
        let argv = tokenize(line);
        match argv.first().map(String::as_str) {
            Some("challenge") => {
                // `challenge <N> p=34`
                if let Some(n) = argv.get(1).and_then(|s| s.parse::<i32>().ok()) {
                    self.challenge = n;
                    let line = format!(
                        "connect {} {} {} \"{}\"\n",
                        PROTOCOL_VERSION,
                        self.qport,
                        n,
                        self.userinfo.as_str()
                    );
                    return Some(oob_line(&line));
                }
            }
            Some("client_connect") if self.netchan.is_none() => {
                // Netchan up; queue the reliable `new`. (Dup client_connect is ignored.)
                self.open_netchan();
            }
            Some("client_connect") => {}
            Some("print") if self.state == ConnState::Connecting => {
                // The server rejects at `SVC_Directconnect` — before `client_connect`,
                // i.e. before a netchan exists. So an OOB `print` received while we are
                // still `Connecting` is a handshake rejection (`Server is full.`,
                // `Bad challenge.`, `Connection refused.`, protocol/password), not chat.
                // Once Active, chat/MOTD arrives in-band as `svc_print` (see `on_payload`).
                let reason = line.strip_prefix("print").unwrap_or(line).trim();
                self.reject_reason = Some(reason.to_string());
                self.state = ConnState::Rejected;
            }
            _ => {}
        }
        None
    }

    fn on_payload(&mut self, payload: &[u8]) -> Option<Bytes> {
        let payload_hex: Vec<u8> = payload.iter().take(96).copied().collect();
        let mut r = Reader::new(payload);
        loop {
            match parse_message(&mut r) {
                Ok(SvcEvent::ServerData(sd)) => {
                    self.serverdata = Some(sd.clone());
                    // A new level's baselines replace the old one. The reference client
                    // frees `cl_entities` right here — `CL_ParseServerData` →
                    // `CL_ClearState` → `CL_ClearEntities` (`cl_parse.c:899`,
                    // `cl_main.c:394-405`) — and the server sends `serverdata` BEFORE the
                    // baseline block, so clearing here can never drop a live baseline.
                    // It is also the recovery that stops level N's baselines poisoning
                    // level N+1's frames if a `reconnect` stufftext is ever missed.
                    self.baselines.clear();
                    // YamagiQ2 sends "cmd configstrings N 0" in this same reliable block.
                    // We respond via StuffText handling and only send "begin" on "precache".
                    self.state = ConnState::Active;
                }
                Ok(SvcEvent::ConfigString { index, value }) => {
                    self.write_configstring(index, value);
                }
                Ok(SvcEvent::StuffText(s)) => {
                    if let Some(server_cmd) = s.strip_prefix("cmd ") {
                        // "cmd X" = forward X to the server as a reliable stringcmd.
                        // YamagiQ2 drives configstring pulling with "cmd configstrings N K".
                        if let Some(nc) = self.netchan.as_mut() {
                            nc.message_mut().write_u8(ClcOp::Stringcmd.into());
                            nc.message_mut().write_string(server_cmd);
                        }
                    } else if s.starts_with("precache") && !self.begin_queued {
                        // Server finished sending configstrings + baselines; spawn us.
                        if let Some(sd) = &self.serverdata {
                            let servercount = sd.servercount;
                            if let Some(nc) = self.netchan.as_mut() {
                                nc.message_mut().write_u8(ClcOp::Stringcmd.into());
                                nc.message_mut()
                                    .write_string(&format!("begin {servercount}"));
                                self.begin_queued = true;
                            }
                        }
                    } else if s.starts_with("changing") {
                        // Map change, part 1 (`sv_init.c:614` broadcasts "changing\n"):
                        // the level is unloading. Mirror `CL_Changing_f`
                        // (`cl_network.c:436`): drop out of Active but KEEP the netchan —
                        // the server retains our client slot across the change.
                        self.reset_level_state();
                        self.state = ConnState::Connected;
                    } else if s.starts_with("reconnect") {
                        // Map change, part 2 (`sv_init.c:654` broadcasts "reconnect\n"):
                        // the new level is up. Mirror `CL_Reconnect_f` while connected
                        // (`cl_network.c:468`): request a fresh serverdata over the SAME
                        // netchan with a reliable "new" — no challenge/connect redo.
                        // The "new" is NOT queued here: the whole fleet receives this
                        // broadcast in the same instant, and a 40-client simultaneous
                        // configstring pump overflows the server's per-client reliable
                        // channel (`SV_SendDisconnect`, `sv_send.c:577` — observed live).
                        // The caller staggers [`Conn::send_new`] to break the herd.
                        self.reset_level_state();
                        self.serverdata = None;
                        self.reset_configstrings();
                        self.state = ConnState::Connected;
                        self.new_pending = true;
                    }
                    // Other stufftext ("kick", "cmd startdlights", etc.) is ignored.
                }
                Ok(SvcEvent::Print { level, text }) => {
                    self.prints.push(PrintMsg { level, text });
                    // Cap so a MOTD/chat burst between ticks can't grow this.
                    if self.prints.len() > PRINT_BUFFER_CAP {
                        let drop_n = self.prints.len() - PRINT_BUFFER_CAP;
                        self.prints.drain(0..drop_n);
                    }
                }
                Ok(SvcEvent::Spawnbaseline(state)) => {
                    // Level-load block only. The frame decoder needs these: the server
                    // omits every field of a new entity that still equals its baseline
                    // (`sv_entities.c:108-113`). One message per baseline, no end
                    // sentinel — see the arm in `parse.rs` for the vendor citation.
                    self.baselines.set(&state);
                }
                Ok(SvcEvent::Nop) => {}
                Ok(SvcEvent::Disconnect) => {
                    // The reason (if any) rides as svc_print in the same or an earlier
                    // payload — callers should drain_prints() on seeing Disconnected.
                    // The hex head is a live-debug lens: it distinguishes a genuine
                    // `svc_disconnect` from a parser desync landing on a 0x07 byte.
                    tracing::warn!(
                        state = ?self.state,
                        payload_len = payload.len(),
                        head = %hex_head(&payload_hex),
                        "server sent svc_disconnect"
                    );
                    self.state = ConnState::Disconnected;
                    break;
                }
                Ok(SvcEvent::Reconnect) => {
                    // Server-forced hard reconnect: restart the handshake from scratch.
                    // Clear all per-level state too — the next serverdata is a new level.
                    self.reset_level_state();
                    self.serverdata = None;
                    self.reset_configstrings();
                    self.netchan = None;
                    self.state = ConnState::Connecting;
                    return Some(oob_line("getchallenge\n"));
                }
                // svc_frame → decode the full snapshot (Plan 04), using this level's
                // baselines as the delta source for entities new to it (Plan 75 T1);
                // other un-handled ops (sound, playerinfo, …) stop the parse here.
                Ok(SvcEvent::Unhandled(op)) if SvcOp::from_u8(op) == Some(SvcOp::Frame) => {
                    match parse_frame(&mut r, &self.ring, &self.baselines) {
                        Ok(frame) => {
                            self.ring.store(frame.clone());
                            self.frame = Some(frame);
                        }
                        Err(_) => break,
                    }
                }
                Ok(SvcEvent::Unhandled(_)) | Err(_) => break,
            }
        }
        None
    }

    /// Whether a soft map change is waiting for [`Conn::send_new`] to be called.
    pub fn rejoin_pending(&self) -> bool {
        self.new_pending
    }

    /// Queue the reliable `"new"` that answers a soft map change's `stufftext
    /// "reconnect"` (rides the next transmit). The caller staggers this per bot so a
    /// fleet doesn't hit the fresh server with 40 simultaneous configstring pumps.
    pub fn send_new(&mut self) {
        self.new_pending = false;
        if let Some(nc) = self.netchan.as_mut() {
            nc.message_mut().write_u8(ClcOp::Stringcmd.into());
            nc.message_mut().write_string("new");
        }
    }

    /// Re-issue the handshake request while stuck in `Connecting`, else `None`.
    ///
    /// UDP guarantees nothing, and after a server-forced hard reconnect (rcon `map X`
    /// runs `SV_InitGame` → `SV_FinalMessage` with `svc_reconnect`, wiping every client
    /// slot) the server answers nothing while the new level loads — a single
    /// `getchallenge` sent into that window is simply swallowed. Real clients resend
    /// every ~3 s (`CL_CheckForResend`, `cl_main.c`); callers should pace this the same
    /// way. Restarting from `getchallenge` is always safe: `SV_GetChallenge` re-issues
    /// per-address and a duplicate `client_connect` is ignored by [`Conn::on_oob`].
    pub fn resend_connect(&self) -> Option<Bytes> {
        if self.state != ConnState::Connecting {
            return None;
        }
        Some(oob_line("getchallenge\n"))
    }

    /// The single site that installs a netchan, so the cmd window can never disagree
    /// with the sequence counter it is indexed against. `Netchan::new` restarts
    /// `outgoing_sequence` at 1, and a fresh window of nullcmds matches it.
    ///
    /// Deliberately NOT reset by [`Conn::reset_level_state`]: a soft map change keeps
    /// the netchan and its sequence counting (asserted by
    /// `map_change_stufftext_rehandshakes_on_live_netchan`), so clearing the window
    /// there would punch a 3-sequence hole — the hazard this field exists to close.
    /// Vendor agrees: `CL_Changing_f` leaves `cl.cmds` intact; only `CL_ClearState`
    /// (full disconnect) zeroes it.
    fn open_netchan(&mut self) {
        let mut nc = Netchan::new(self.qport);
        nc.message_mut().write_u8(ClcOp::Stringcmd.into());
        nc.message_mut().write_string("new");
        self.netchan = Some(nc);
        self.cmd_window = [Usercmd::default(); 3];
        self.state = ConnState::Connected;
    }

    /// Drop the per-level snapshot state (frame history + baselines + spawn latch) when
    /// the server changes levels. Stale [`FrameRing`] entries would poison delta decode
    /// against the new level's frames, and so would stale [`Baselines`]: a level N
    /// entity number reused by level N+1 would delta against the wrong level's state.
    /// `begin_queued` must re-arm so the next `precache` stufftext queues a fresh
    /// `begin <servercount>`.
    ///
    /// The single clearing site for all three level-change paths (stufftext `changing`,
    /// stufftext `reconnect`, `svc_reconnect`); the `ServerData` arm clears
    /// `baselines` again, which is idempotent and is the recovery for a missed
    /// `reconnect`.
    fn reset_level_state(&mut self) {
        self.begin_queued = false;
        self.new_pending = false;
        self.frame = None;
        self.ring = FrameRing::new();
        self.baselines.clear();
    }

    /// The exact triple `build_clc_move` wants: the two cmds already in the window
    /// with `cmd` pinned into the newest slot — vendor's `cl.cmds[seq-2], cmds[seq-1],
    /// cmds[seq]` (`cl_input.c:807-819`). The ONLY way to build the array: the
    /// always-executed `newcmd` slot (`sv_user.c:748`) cannot then be anything but the
    /// intent of THIS packet. Building it per call site instead reintroduces the
    /// off-by-one where the server perpetually runs the PREVIOUS cmd.
    fn cmd_triple(&self, cmd: Usercmd) -> [Usercmd; 3] {
        [self.cmd_window[1], self.cmd_window[2], cmd]
    }

    /// The checksum keys on `outgoing_sequence()` as returned here, while `transmit`
    /// masks bit 31 into `w1` (`netchan.rs:110`); past 2^31 sends the two diverge and
    /// every move is silently ignored. Vendor overflows an `int` the same way, and at
    /// 10 Hz that is ~6.8 years of uptime. The counter is NOT reset by a soft map
    /// change (see [`Conn::open_netchan`]) — only a hard `svc_reconnect` or a process
    /// restart returns it to 1. Documented rather than fixed, so the symptom is not a
    /// mystery.
    ///
    /// The SOLE caller of `Netchan::transmit`: every packet we send, move or not,
    /// shifts the cmd window exactly once. That is the invariant (`Δoutgoing_sequence
    /// == Δwindow pushes`) — a site that transmitted without pushing would make the
    /// server replay pre-gap cmds, the checksum would still pass, and the visible
    /// symptom would be "bot stands still", i.e. a phantom nav bug. Hence: one door.
    ///
    /// `cmd == None` (reliable acks, pre-Active flushes, disconnect) REPEATS the
    /// newest slot. That packet carries no `clc_move`, so nothing in the slot reaches
    /// the server at all — `cl->lastcmd` is written only by the `clc_move` arm (and
    /// zeroed at connect, `sv_user.c:105`/`:751`) — so the push is purely local
    /// bookkeeping: it keeps the window aligned with the sequence the packet consumed.
    /// A cmd-less transmit is a first-class vendor pattern, not our invention
    /// (`cl_input.c:761` sends a header-only packet the same way). Skipping the push
    /// would leave the NEXT `clc_move`'s triple drawn from pre-gap sequences, and a
    /// recovery would replay stale cmds. Repeating the newest is the cheapest
    /// non-surprising filler (a nullcmd would also freeze pmove's time base if it ever
    /// were replayed).
    fn transmit_payload(&mut self, payload: Vec<u8>, cmd: Option<Usercmd>) -> Option<Bytes> {
        let push = cmd.unwrap_or(self.cmd_window[2]);
        let nc = self.netchan.as_mut()?;
        // Read only where the tripwire below compiles (release would flag it unused).
        #[cfg(debug_assertions)]
        let seq = nc.outgoing_sequence();
        #[cfg(debug_assertions)]
        if let Some(&first) = payload.first() {
            // Every non-empty unreliable body must start with an opcode the server's
            // switch actually handles. `ClcOp::from_u8` maps 0 to `ClcOp::Bad`, and
            // `clc_bad` is NOT a `case` in `SV_ReadClientMessage`, so a 0 byte takes
            // the same `default:` → `SV_DropClient` arm as any other garbage byte —
            // hence `matches!` on the handled set rather than `from_u8(..).is_some()`.
            // An empty body is legal (header-only flush; the server breaks on `-1`).
            debug_assert!(
                matches!(
                    ClcOp::from_u8(first),
                    Some(ClcOp::Nop | ClcOp::Move | ClcOp::Userinfo | ClcOp::Stringcmd)
                ),
                "payload starts with {first:#04x}, which the server reads as an \
                 unknown command char and answers by dropping us (sv_user.c:663-666)"
            );
        }
        #[cfg(debug_assertions)]
        if payload.first() == Some(&u8::from(ClcOp::Move)) {
            // Debug-build tripwire for payload/push drift, NOT for the Δseq invariant
            // above (it would not have caught `[cmd, cmd, cmd]`). Decodes our own
            // packet with the server's own checksum check and pins that the newest
            // slot carries the cmd this transmit was given.
            let (_sf, cmds) = q2proto::parse_clc_move(&payload, seq)
                .expect("debug build: our own clc_move must pass the server's check");
            debug_assert_eq!(cmds[2], push, "newest slot must carry this packet's cmd");
        }
        let pkt = nc.transmit(&payload);
        self.cmd_window = [self.cmd_window[1], self.cmd_window[2], push];
        Some(pkt)
    }

    /// The window, for tests (push-per-transmit and repeat-newest assertions).
    #[cfg(test)]
    fn cmd_window(&self) -> [Usercmd; 3] {
        self.cmd_window
    }

    /// The baseline table, for tests (stored / cleared-on-reset assertions). Same
    /// `#[cfg(test)]` discipline as [`Conn::cmd_window`]: no consumer outside `client`
    /// reads baselines yet, so it is not public API. Promote it when one appears.
    #[cfg(test)]
    fn baselines(&self) -> &Baselines {
        &self.baselines
    }

    /// Build a heartbeat frame. Once Active, send a real `clc_move` with a
    /// SYNTHESIZED walk-forward cmd (`forwardmove: 400`) — this is NOT the brain's
    /// intent; the fleet and scenarios drive real movement through [`Conn::transmit_cmd`].
    /// It exists so the bare `client::run()` loop moves visibly as a proof of life.
    /// Pre-Active, an empty transmit flushes the queued reliable `new`/`begin` and
    /// refreshes the server's last_received.
    ///
    /// TODO: rename to `heartbeat()` and drop the Active synthesis — a public method
    /// named "keepalive" must not own a movement policy. Any new driver wired through
    /// `client::run()` currently gets a fleet that walks forward by itself.
    pub fn keepalive(&mut self) -> Option<Bytes> {
        if self.state != ConnState::Active {
            return self.transmit_payload(Vec::new(), None);
        }
        let cmd = Usercmd {
            msec: 33,
            forwardmove: 400, // walk forward
            ..Default::default()
        };
        let serverframe = self.frame.as_ref().map(|f| f.serverframe).unwrap_or(-1);
        let [o, m, n] = self.cmd_triple(cmd);
        let seq = self.netchan.as_ref()?.outgoing_sequence();
        let payload = build_clc_move(serverframe, [&o, &m, &n], seq);
        self.transmit_payload(payload, Some(cmd))
    }

    /// Current state.
    pub fn state(&self) -> ConnState {
        self.state
    }

    /// Access the current configstrings table.
    pub fn configstrings(&self) -> &ConfigStrings {
        &self.configstrings
    }

    /// The current [`Conn::cs_revision`] value. A caller memoizing a clone of
    /// [`Conn::configstrings`] re-clones iff this changed since its cached value;
    /// unchanged means the table is byte-identical and the clone can be skipped.
    pub fn cs_revision(&self) -> u64 {
        self.cs_revision
    }

    /// The current [`Conn::model_revision`] value. A caller caching a
    /// modelindex→classification table keys on this rather than
    /// [`Conn::cs_revision`], so configstring traffic outside the model range
    /// (item pickups, player skins, lightstyles) does not force a rebuild.
    pub fn model_revision(&self) -> u64 {
        self.model_revision
    }

    /// The ONLY writer into `configstrings` after construction: store one slot and
    /// bump [`Conn::cs_revision`] so memoizing callers notice. Route every
    /// `svc_configstring` through here — a direct `self.configstrings.set(..)` would
    /// change the table WITHOUT bumping, and a caller holding a memoized clone would
    /// serve stale content forever with a green test suite.
    fn write_configstring(&mut self, index: usize, value: String) {
        self.configstrings.set(index, value);
        self.cs_revision = self.cs_revision.wrapping_add(1);
        if (CS_MODELS..CS_MODELS + MAX_MODELS).contains(&index) {
            self.model_revision = self.model_revision.wrapping_add(1);
        }
    }

    /// Drop the whole configstring table for a level change (the `reconnect` stufftext
    /// and `svc_reconnect` paths) and bump BOTH counters. Bumping on reset is the whole
    /// point: without it the counter is UNCHANGED across a total content wipe, so any
    /// caller whose cached revision already equals it keeps serving the previous map's
    /// table forever — immediately, not after some number of later writes. (The
    /// counter living on `Conn` rather than on `ConfigStrings` is what makes it
    /// monotonic across the wipe; see [`Conn::cs_revision`].)
    fn reset_configstrings(&mut self) {
        self.configstrings = ConfigStrings::default();
        self.cs_revision = self.cs_revision.wrapping_add(1);
        // Unconditional, not range-scoped: a wipe DOES change what every modelindex
        // resolves to, so it is a model-range event whatever caused it.
        self.model_revision = self.model_revision.wrapping_add(1);
    }

    /// Drain `svc_print` lines accumulated since the last call (obituaries, chat,
    /// MOTD). The brain feeds these to the danger heatmap (Plan 08 T1). Returns
    /// the [`PrintMsg`]s (level + text) in arrival order; the buffer is cleared.
    /// Callers that only want the text (e.g. a kick reason) map it out.
    pub fn drain_prints(&mut self) -> Vec<PrintMsg> {
        std::mem::take(&mut self.prints)
    }

    /// Our player's world-space origin from the most recent frame, if any.
    pub fn self_origin(&self) -> Option<[f32; 3]> {
        self.frame
            .as_ref()
            .map(|f| f.playerstate.pmove.origin_f32())
    }

    /// Queue a reliable `clc_stringcmd "<text>"` to be sent to the server on the
    /// next transmit. This is how a client issues commands the game DLL consumes
    /// via `ClientCommand` — e.g. `use Rocket Launcher` to switch weapons, since
    /// Q2 ignores `usercmd.impulse`. No-op before the netchan is up.
    pub fn queue_stringcmd(&mut self, text: &str) {
        if let Some(nc) = self.netchan.as_mut() {
            nc.message_mut().write_u8(ClcOp::Stringcmd.into());
            nc.message_mut().write_string(text);
        }
    }

    /// Build and transmit a move frame with the provided usercmd.
    /// Pre-active: flushes the reliable queue with an empty payload.
    /// Active: `clc_move` carrying `[oldest, mid, newest]` — the previous two cmds plus
    /// `cmd` as the newest, so a dropped packet costs a stale tick, not a lost one
    /// (`cl_input.c:807-819`, `sv_user.c:727-750`).
    ///
    /// A cmd submitted while not `Active` is DISCARDED, not queued (mid-map-change the
    /// server would ignore it anyway) — the caller cannot tell, so don't treat the
    /// return value as an acknowledgement that `cmd` reached the wire.
    pub fn transmit_cmd(&mut self, cmd: &Usercmd) -> Option<Bytes> {
        if self.state != ConnState::Active {
            return self.transmit_payload(Vec::new(), None);
        }
        let serverframe = self.frame.as_ref().map(|f| f.serverframe).unwrap_or(-1);
        let [o, m, n] = self.cmd_triple(*cmd);
        let seq = self.netchan.as_ref()?.outgoing_sequence();
        let payload = build_clc_move(serverframe, [&o, &m, &n], seq);
        self.transmit_payload(payload, Some(*cmd))
    }

    /// Send the clean disconnect notice: `clc_stringcmd` + `"disconnect"`, three
    /// separate transmits, per `CL_Disconnect` (`cl_network.c:331-337`). Returns one
    /// packet per transmit (three distinct sequences) for the caller to write; empty
    /// if the netchan never came up, in which case there is nothing to disconnect from.
    ///
    /// No trailing NUL: vendor builds `final[0] = clc_stringcmd` then
    /// `strcpy(final + 1, "disconnect")` and transmits `strlen(final)` == 11, which
    /// excludes the terminator. Three transmits rather than one packet written to the
    /// socket thrice: each advances `outgoing_sequence`, so a server that loses copy 1
    /// still sees the sequence it expects at copy 2, and the cmd window stays aligned
    /// with the sequence counter (see [`Conn::transmit_payload`]).
    ///
    /// The payoff is the `clc_stringcmd` arm's `cs_zombie` check (`sv_user.c:763-766`):
    /// the server runs `disconnect` as a user command, the client becomes a zombie, and
    /// the read loop returns — freeing the slot. A payload with a bad first byte takes
    /// the `default:` arm instead (`:663-666`): `SV_DropClient` plus a scolding in the
    /// log of a server we do not own, which is what this method used to send.
    #[must_use = "the returned packets ARE the disconnect notice; dropping them \
                  leaves the slot as a CNCT ghost until the server times it out"]
    pub fn disconnect(&mut self) -> Vec<Bytes> {
        let mut payload = Vec::with_capacity(1 + b"disconnect".len());
        payload.push(u8::from(ClcOp::Stringcmd));
        payload.extend_from_slice(b"disconnect");
        (0..DISCONNECT_TRANSMITS)
            .filter_map(|_| self.transmit_payload(payload.clone(), None))
            .collect()
    }
}

/// First bytes of a payload as spaced hex — live-debug lens for unexpected messages.
fn hex_head(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Build a connectionless datagram carrying `line`.
fn oob_line(line: &str) -> Bytes {
    let mut w = Writer::new();
    write_oob(&mut w, line);
    w.freeze()
}

/// Connect to `addr`, run the handshake, and keep the connection alive until the server
/// disconnects or an error occurs. (Live verification is Plan 03 T8.)
pub async fn run(addr: SocketAddr, name: &str, qport: u16) -> std::io::Result<()> {
    let sock = UdpSocket::bind("0.0.0.0:0").await?;
    sock.connect(addr).await?;
    let mut conn = Conn::new(addr, name, qport);

    if let Some(pkt) = conn.start() {
        sock.send(&pkt).await?;
    }

    let mut buf = vec![0u8; 4096];
    let mut ticker = time::interval(Duration::from_millis(100));
    let mut ticks = 0u32;
    // Plan 57: ack the `clc_move` on frame arrival (mirrors the fleet loop in
    // `qbots/src/main.rs`), so the server measures our reply ~1 RTT after it sent the
    // frame instead of RTT + up-to-100 ms of free-running timer phase. The timer is
    // demoted to a keepalive that only fires when frames stall (no send in ~90 ms).
    const KEEPALIVE_GAP: Duration = Duration::from_millis(90);
    let mut last_send = time::Instant::now();
    loop {
        tokio::select! {
            res = sock.recv(&mut buf) => {
                let n = res?;
                let prev_sf = conn.frame.as_ref().map(|f| f.serverframe);
                if let Some(pkt) = conn.on_recv(&buf[..n]) {
                    let _ = sock.send(&pkt).await;
                }
                if conn.state() == ConnState::Disconnected {
                    break;
                }
                // A freshly-decoded frame → ack it immediately when Active.
                if conn.state() == ConnState::Active
                    && conn.frame.as_ref().map(|f| f.serverframe) != prev_sf
                {
                    if let Some(pkt) = conn.keepalive() {
                        let _ = sock.send(&pkt).await;
                        last_send = time::Instant::now();
                    }
                }
            }
            _ = ticker.tick() => {
                // Keepalive fallback: only send here if no frame-triggered send happened
                // in the last ~90 ms (frames stalled), so we don't double the send rate.
                let keepalive_due = conn.state() != ConnState::Active
                    || time::Instant::now().duration_since(last_send) >= KEEPALIVE_GAP;
                if keepalive_due {
                    if let Some(pkt) = conn.keepalive() {
                        let _ = sock.send(&pkt).await;
                        last_send = time::Instant::now();
                    }
                }
                // ~1s heartbeat: state + latest frame's serverframe, entity count, origin.
                ticks = ticks.wrapping_add(1);
                if ticks.is_multiple_of(10) {
                    match &conn.frame {
                        Some(f) => {
                            let o = f.playerstate.pmove.origin_f32();
                            tracing::debug!(
                                state = ?conn.state(),
                                frame = f.serverframe,
                                ents = f.entities.len(),
                                "origin=({:.1},{:.1},{:.1})",
                                o[0], o[1], o[2]
                            );
                        }
                        None => tracing::debug!(state = ?conn.state(), "(no frame yet)"),
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use q2proto::SvcOp;

    fn addr() -> SocketAddr {
        "127.0.0.1:27910".parse().unwrap()
    }

    /// A server→client connectionless reply: 0xff×4 + `line`.
    fn server_oob(line: &str) -> Bytes {
        let mut w = Writer::new();
        write_oob(&mut w, line);
        w.freeze()
    }

    /// A server→client netchan packet: 8-byte header (seq, ack) + `payload`. No qport
    /// (servers don't send one).
    fn server_frame(sequence: u32, ack: u32, payload: &[u8]) -> Bytes {
        let mut w = Writer::new();
        w.write_i32(sequence as i32); // w1: seq, no reliable bit
        w.write_i32(ack as i32); // w2: ack, no reliable bit
        w.write_bytes(payload);
        w.freeze()
    }

    fn serverdata_payload() -> Bytes {
        let mut w = Writer::new();
        w.write_u8(SvcOp::Serverdata.into());
        w.write_i32(34); // protocol
        w.write_i32(4242); // servercount
        w.write_u8(0); // attractloop
        w.write_string("baseq2");
        w.write_i16(0); // playernum
        w.write_string("q2dm1");
        w.freeze()
    }

    #[test]
    fn handshake_walks_to_active() {
        let mut c = Conn::new(addr(), "qbots", 1234);

        // 1. start → getchallenge, state Connecting.
        let out = c.start().expect("emits getchallenge");
        assert!(is_oob(&out));
        assert_eq!(c.state(), ConnState::Connecting);

        // 2. server: challenge → we emit the connect OOB.
        let out = c.on_recv(&server_oob("challenge 999 p=34\n"));
        assert!(out.is_some(), "connect packet emitted");
        assert_eq!(c.state(), ConnState::Connecting);

        // 3. server: client_connect → netchan up, "new" queued, state Connected.
        let out = c.on_recv(&server_oob("client_connect\n"));
        assert!(out.is_none(), "new rides the next keepalive");
        assert_eq!(c.state(), ConnState::Connected);

        // 4. keepalive → a frame carrying the reliable "new".
        let frame = c.keepalive().expect("frame");
        // header(8) + qport(2) + reliable payload (Stringcmd 1B + "new\0" 4B)
        assert!(frame.len() >= 15);

        // 5. server sends svc_serverdata + stufftext "cmd configstrings 4242 0".
        // YamagiQ2 drives configstring pulling via stufftext; "begin" is queued only
        // when "precache" stufftext arrives (not immediately on serverdata).
        let mut sd_payload = serverdata_payload().to_vec();
        let mut w = q2proto::Writer::new();
        w.write_u8(SvcOp::Stufftext.into());
        w.write_string("cmd configstrings 4242 0\n");
        sd_payload.extend_from_slice(&w.freeze());
        let pkt = server_frame(1, 1, &sd_payload);
        c.on_recv(&pkt);
        assert_eq!(c.state(), ConnState::Active);
        let sd = c.serverdata.as_ref().unwrap();
        assert_eq!(sd.servercount, 4242);
        assert_eq!(sd.levelname, "q2dm1");
        // "begin" is NOT yet queued (waiting for "precache").
        assert!(!c.begin_queued, "begin must not be queued before precache");

        // 6. server later sends stufftext "precache 4242" → "begin 4242" is queued.
        let mut w2 = q2proto::Writer::new();
        w2.write_u8(SvcOp::Stufftext.into());
        w2.write_string("precache 4242\n");
        let pkt2 = server_frame(2, 1, &w2.freeze());
        c.on_recv(&pkt2);
        assert!(c.begin_queued, "begin queued after precache");

        // 7. next keepalive → a frame carrying the reliable "begin".
        let frame2 = c.keepalive().expect("frame");
        assert!(frame2.len() >= 10);
    }

    #[test]
    fn server_full_reject_is_classified() {
        let mut c = Conn::new(addr(), "qbots", 1234);
        c.start();
        assert_eq!(c.state(), ConnState::Connecting);
        // Server refuses the connect: OOB `print\nServer is full.\n` (pre-netchan).
        let out = c.on_recv(&server_oob("print\nServer is full.\n"));
        assert!(out.is_none(), "a reject emits no reply");
        assert_eq!(c.state(), ConnState::Rejected);
        assert_eq!(c.reject_reason.as_deref(), Some("Server is full."));
    }

    #[test]
    fn other_reject_reasons_are_captured() {
        for msg in [
            "Bad challenge.",
            "Connection refused.",
            "Server is protocol version 34.",
        ] {
            let mut c = Conn::new(addr(), "qbots", 7);
            c.start();
            c.on_recv(&server_oob(&format!("print\n{msg}\n")));
            assert_eq!(c.state(), ConnState::Rejected, "{msg} must reject");
            assert_eq!(c.reject_reason.as_deref(), Some(msg));
        }
    }

    #[test]
    fn inband_print_after_active_is_not_a_reject() {
        // An OOB print only rejects while Connecting. Once past the handshake, a stray
        // OOB print must not flip us to Rejected (defensive — real chat is in-band).
        let mut c = Conn::new(addr(), "qbots", 9);
        c.start();
        c.on_recv(&server_oob("challenge 999 p=34\n"));
        c.on_recv(&server_oob("client_connect\n"));
        assert_eq!(c.state(), ConnState::Connected);
        c.on_recv(&server_oob("print\nhello\n"));
        assert_eq!(
            c.state(),
            ConnState::Connected,
            "print past Connecting is ignored"
        );
        assert!(c.reject_reason.is_none());
    }

    /// A netchan payload of just `svc_stufftext "<text>"`.
    fn stufftext_payload(text: &str) -> Bytes {
        let mut w = Writer::new();
        w.write_u8(SvcOp::Stufftext.into());
        w.write_string(text);
        w.freeze()
    }

    /// A `svc_spawnbaseline` for entity 5: `modelindex = 7`, `origin = (100,200,300)`.
    /// Mirrors `SV_AddBaselines` → `MSG_WriteDeltaEntity(NULL, base, …, true, true)`
    /// (`sv_user.c:194-195`); the byte-by-byte breakdown is in the parse.rs test.
    fn baseline_payload() -> Bytes {
        let mut w = Writer::new();
        w.write_u8(SvcOp::Spawnbaseline as u8);
        w.write_u8(0x83); // U_MOREBITS1 | U_ORIGIN2 | U_ORIGIN1
        w.write_u8(0x0a); // U_MODEL (bit 11)
        w.write_u8(5); // entity number (byte; no U_NUMBER16)
        w.write_u8(7); // modelindex
        w.write_coord(100.0);
        w.write_coord(200.0);
        w.write_coord(300.0);
        w.freeze()
    }

    /// An UNCOMPRESSED frame (`deltaframe = -1` → `old == None`, so every entity takes
    /// the baseline branch — the level-start case F13 is about) in which entity 5 says
    /// nothing but its server-stamped `old_origin`. The prefix `80 80 80 01` is
    /// `U_OLDORIGIN` (bit 24) with all three MOREBITS flags set at once
    /// (`movemsg.c:352-368`); `U_OLDORIGIN` is always present on a new entity
    /// (`movemsg.c:348-351`).
    fn mover_frame_payload(serverframe: i32, old_origin: [f32; 3]) -> Bytes {
        let mut w = Writer::new();
        w.write_u8(SvcOp::Frame.into()); // opcode; `parse_frame` takes it as consumed
        w.write_i32(serverframe);
        w.write_i32(-1); // deltaframe: uncompressed
        w.write_u8(0); // surpressCount
        w.write_u8(0); // areabits len = 0
        w.write_u8(SvcOp::Playerinfo as u8);
        w.write_i16(0); // player_state flags = 0
        w.write_i32(0); // stats bitmask = 0
        w.write_u8(SvcOp::Packetentities as u8);
        w.write_u8(0x80); // U_MOREBITS1
        w.write_u8(0x80); // U_MOREBITS2
        w.write_u8(0x80); // U_MOREBITS3
        w.write_u8(0x01); // U_OLDORIGIN (bit 24)
        w.write_u8(5); // entity number
        w.write_pos(old_origin);
        w.write_u8(0); // end sentinel: MSG_WriteShort(0)
        w.write_u8(0);
        w.freeze()
    }

    /// A netchan payload of just `svc_configstring <index> "<value>"`.
    fn configstring_payload(index: i16, value: &str) -> Bytes {
        let mut w = Writer::new();
        w.write_u8(SvcOp::Configstring.into());
        w.write_i16(index);
        w.write_string(value);
        w.freeze()
    }

    /// The callers' memoization trusts `cs_revision` absolutely: a mutation that
    /// fails to bump it serves a stale clone forever, silently and green. Pin both
    /// mutators. Exact values are assertable because the counter is per-`Conn`
    /// (a fresh Conn starts at 0 and `active_conn` feeds no `svc_configstring` —
    /// "cmd configstrings" is StuffText passthrough, not a table write).
    #[test]
    fn configstring_write_bumps_cs_revision() {
        let mut c = active_conn();
        assert_eq!(c.cs_revision(), 0, "the handshake writes no configstring");

        c.on_recv(&server_frame(
            4,
            3,
            &configstring_payload(32, "models/player.md2"),
        ));
        assert_eq!(c.cs_revision(), 1, "one write = one bump");
        assert_eq!(c.configstrings().get(32), Some("models/player.md2"));

        c.on_recv(&server_frame(
            5,
            3,
            &configstring_payload(33, "models/totem.md2"),
        ));
        assert_eq!(c.cs_revision(), 2);
        assert_eq!(c.configstrings().get(33), Some("models/totem.md2"));
    }

    /// A level change empties the table, and a memoized clone made on the PREVIOUS
    /// level must never be reused for the new one. The counter lives on `Conn`, not
    /// on the [`ConfigStrings`] it tracks, so the wipe cannot reset it back to a
    /// value a cached caller already holds. This is the false-match the per-`Conn`
    /// design exists to prevent: with a field-reset-to-0 design, the new level's
    /// first write would land on rev 1 again — equal to the stale rev below —
    /// while the content differs.
    #[test]
    fn level_reset_bumps_cs_revision_so_a_stale_clone_never_false_matches() {
        let mut c = active_conn();
        c.on_recv(&server_frame(
            4,
            3,
            &configstring_payload(32, "models/old_map.md2"),
        ));
        let stale_rev = c.cs_revision();
        assert_eq!(stale_rev, 1);

        // Map change part 2: stufftext "reconnect" → the table is wiped.
        c.on_recv(&server_frame(5, 3, &stufftext_payload("reconnect\n")));
        assert_eq!(c.state(), ConnState::Connected, "reset path taken");
        assert!(
            c.cs_revision() > stale_rev,
            "reset must bump: rev-0 content is NOT the old table, and the counter \
             must never hand back a value a cached caller already holds"
        );
        assert_eq!(c.configstrings().get(32), None, "the table is wiped");

        // Refill the SAME index with the new level's model: the memoizing caller
        // sees a moved revision and re-clones.
        c.on_recv(&server_frame(
            6,
            4,
            &configstring_payload(32, "models/new_map.md2"),
        ));
        assert_ne!(
            c.cs_revision(),
            stale_rev,
            "a new-level write must not reuse the stale rev"
        );
        assert_eq!(c.configstrings().get(32), Some("models/new_map.md2"));
    }

    /// The range scoping is what earns the second counter: the model range is written
    /// only at level load, while `CS_PLAYERSKINS` (every spawn/respawn,
    /// `client.c:1870`) and `CS_LIGHTS` (`g_misc.c:761`) churn mid-match outside it, so
    /// keying the cache on `cs_revision` would rebuild an unchanged table on every
    /// respawn. Pins the boundary at BOTH edges — the index just below the range, the
    /// two endpoints, and `CS_SOUNDS` (288), the first index above it, which is the
    /// one a hand-written `index > CS_MODELS` check would wrongly admit.
    #[test]
    fn only_model_range_writes_bump_model_revision() {
        let mut c = active_conn();
        assert_eq!((c.cs_revision(), c.model_revision()), (0, 0));

        // Each feed gets its OWN ascending sequence: `Netchan::process` discards a
        // packet whose sequence does not advance (`netchan.rs:145`), so reusing one
        // would make the 2nd and 3rd assertions pass because the packet was DROPPED,
        // not because the range check rejected the index. `active_conn` ends at seq 3.
        for (n, &out) in [CS_MODELS - 1, CS_MODELS + MAX_MODELS, 1312]
            .iter()
            .enumerate()
        {
            c.on_recv(&server_frame(
                4 + n as u32,
                3,
                &configstring_payload(out as i16, "models/off_range.md2"),
            ));
            assert_eq!(
                (c.cs_revision(), c.model_revision()),
                (1 + n as u64, 0),
                "index {out} is outside CS_MODELS..CS_MODELS+MAX_MODELS: the table \
                 revision climbs, the model revision must not"
            );
        }

        // In range, both endpoints.
        for (n, &idx) in [CS_MODELS, CS_MODELS + MAX_MODELS - 1].iter().enumerate() {
            c.on_recv(&server_frame(
                7 + n as u32,
                3,
                &configstring_payload(idx as i16, "models/w_shotgun.md2"),
            ));
            assert_eq!(
                (c.cs_revision(), c.model_revision()),
                (4 + n as u64, 1 + n as u64),
                "index {idx} is IN the model range and bumps both"
            );
        }

        // A level wipe IS a model event whatever wrote it: both counters climb.
        c.on_recv(&server_frame(9, 3, &stufftext_payload("reconnect\n")));
        assert_eq!(
            (c.cs_revision(), c.model_revision()),
            (6, 3),
            "reset bumps both unconditionally"
        );
    }

    /// A server→client netchan packet whose ack word also acknowledges the client's
    /// in-flight reliable stream (bit 31 of w2 = the client's even/odd toggle).
    fn server_frame_rel_ack(sequence: u32, ack: u32, rel_toggle: u32, payload: &[u8]) -> Bytes {
        let mut w = Writer::new();
        w.write_i32(sequence as i32); // w1: seq, no reliable bit
        w.write_i32((ack | (rel_toggle << 31)) as i32); // w2: ack + reliable-ack toggle
        w.write_bytes(payload);
        w.freeze()
    }

    /// Walk a fresh Conn through the handshake to Active with servercount 4242,
    /// flushing + acking every client reliable so none linger in the netchan.
    fn active_conn() -> Conn {
        let mut c = Conn::new(addr(), "qbots", 1234);
        c.start();
        c.on_recv(&server_oob("challenge 999 p=34\n"));
        c.on_recv(&server_oob("client_connect\n"));
        c.keepalive(); // flush the reliable "new" (client toggle → 1)
        let mut payload = serverdata_payload().to_vec();
        payload.extend_from_slice(&stufftext_payload("cmd configstrings 4242 0\n"));
        c.on_recv(&server_frame_rel_ack(1, 1, 1, &payload)); // acks "new"
        c.keepalive(); // flush "cmd configstrings 4242 0" (toggle → 0)
        c.on_recv(&server_frame_rel_ack(
            2,
            2,
            0,
            &stufftext_payload("precache 4242\n"),
        ));
        assert!(c.begin_queued);
        c.keepalive(); // flush "begin 4242" (toggle → 1)
        c.on_recv(&server_frame_rel_ack(3, 3, 1, &[])); // acks "begin"
        assert_eq!(c.state(), ConnState::Active);
        c
    }

    /// A fresh `active_conn()` has no reliable in flight, so a transmitted packet is
    /// exactly w1(4) + w2(4) + qport(2) of header followed by the message body.
    const HEADER_LEN: usize = 10;

    fn cmd(msec: u8, forwardmove: i16, yaw: i16, buttons: u8) -> Usercmd {
        Usercmd {
            msec,
            buttons,
            angles: [0, yaw, 0],
            forwardmove,
            ..Default::default()
        }
    }

    /// The bug this pins: both send sites used to pass `[cmd, cmd, cmd]`, so a
    /// recovered slot replayed the CURRENT intent instead of the missed one. Decode
    /// our own wire bytes with the server's own parser and assert the triple is the
    /// last three DISTINCT cmds, oldest-first, with `cmd` in the always-run newest
    /// slot (`cl_input.c:807-819`, `sv_user.c:727-750`). This one assertion covers
    /// distinctness, ordering, the nullcmd-rooted delta chain, and the pre- vs
    /// post-push rotation (an off-by-one decodes as `[0, a, b]` and fails).
    #[test]
    fn clc_move_window_sends_three_distinct_cmds_oldest_first() {
        let mut c = active_conn();
        assert!(
            c.frame.is_none(),
            "no frame parsed yet -> acks serverframe -1"
        );
        let (a, b, d) = (
            cmd(10, 100, 1000, 0),
            cmd(11, -200, 2000, 1),
            cmd(12, 0, -3000, 2),
        );

        // Whatever the handshake left in the window (`active_conn` keepalives walk
        // forward once Active, so it is NOT nullcmds here) — the expectation is derived
        // from it, because what matters is the LAST THREE and their ordering.
        let w0 = c.cmd_window();

        let seq = c.netchan.as_ref().unwrap().outgoing_sequence();
        let pkt = c.transmit_cmd(&a).expect("active conn transmits");
        let (sf, got) = q2proto::parse_clc_move(&pkt[HEADER_LEN..], seq).expect("self-valid");
        assert_eq!(sf, -1, "no frame yet, so the ack is -1 (never compress)");
        assert_eq!(
            got,
            [w0[1], w0[2], a],
            "triple = the two kept cmds + current intent"
        );
        assert_eq!(c.cmd_window(), got, "the window is exactly what went out");

        let seq = c.netchan.as_ref().unwrap().outgoing_sequence();
        let pkt = c.transmit_cmd(&b).expect("second cmd");
        let (_, got) = q2proto::parse_clc_move(&pkt[HEADER_LEN..], seq).unwrap();
        assert_eq!(got, [w0[2], a, b], "window slid by exactly one");

        let seq = c.netchan.as_ref().unwrap().outgoing_sequence();
        let pkt = c.transmit_cmd(&d).expect("third cmd");
        let (_, got) = q2proto::parse_clc_move(&pkt[HEADER_LEN..], seq).unwrap();
        assert_eq!(got, [a, b, d], "triple = seq-2, seq-1, seq — all distinct");
    }

    /// `disconnect()` had NO test when the raw-payload bug shipped, which is why it
    /// survived: the code sent `disconnect` with no opcode byte, the server read `d`
    /// (0x64) as an unknown command char and dropped us (`sv_user.c:663-666`), and the
    /// doc comment claimed the correct behaviour. Pins the three properties vendor has
    /// (`cl_network.c:331-337`): the `clc_stringcmd` opcode is present, the string is
    /// NOT NUL-terminated (vendor transmits `strlen(final)` == 11), and the three
    /// copies are three TRANSMITS, i.e. three consecutive sequences — not one packet
    /// written to the socket thrice, which a lost first copy would make useless.
    #[test]
    fn disconnect_sends_opcode_prefixed_stringcmd_on_three_sequences() {
        let mut c = active_conn();
        let newest_before = c.cmd_window()[2];

        let pkts = c.disconnect();
        assert_eq!(pkts.len(), DISCONNECT_TRANSMITS, "vendor sends three");

        let mut seqs = Vec::new();
        for p in &pkts {
            // Nothing reliable is in flight, so the body starts at the header end.
            let body = &p[HEADER_LEN..];
            assert_eq!(
                body[0],
                u8::from(ClcOp::Stringcmd),
                "payload must start with clc_stringcmd, not the bare text"
            );
            assert_eq!(&body[1..], b"disconnect", "no trailing NUL (vendor strlen)");
            let w1 = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
            assert_eq!(
                w1 >> 31,
                0,
                "this test slices at HEADER_LEN, which is only the body start while \
                 nothing reliable is in flight — if this fires, the body offset moved"
            );
            seqs.push(w1 & !(1 << 31));
        }
        assert_eq!(
            seqs,
            [seqs[0], seqs[0] + 1, seqs[0] + 2],
            "three transmits advance outgoing_sequence by one each"
        );
        assert_eq!(
            c.cmd_window(),
            [newest_before; 3],
            "three cmd-less transmits slide the window three times, repeating newest"
        );
    }

    /// A server packet with the reliable bit set (w1 bit 31), carrying no message body.
    fn reliable_server_packet(sequence: u32, ack: u32) -> Bytes {
        let mut w = Writer::new();
        w.write_i32((sequence | (1 << 31)) as i32);
        w.write_i32(ack as i32); // no reliable-ack bit
        w.freeze()
    }

    /// A minimal `svc_frame` body (mirrors q2proto's `minimal_frame_body`): header,
    /// no areabits, a null playerinfo, an empty packetentities. Parsing one is what
    /// makes the conn `spawned()` — vendor's ca_active.
    fn frame_payload(serverframe: i32) -> Bytes {
        let mut w = Writer::new();
        w.write_u8(SvcOp::Frame.into());
        w.write_i32(serverframe);
        w.write_i32(-1); // uncompressed
        w.write_u8(0); // surpressCount
        w.write_u8(0); // areabits len
        w.write_u8(SvcOp::Playerinfo.into());
        w.write_i16(0); // ps flags
        w.write_i32(0); // stats mask
        w.write_u8(SvcOp::Packetentities.into());
        w.write_i16(0); // end sentinel
        w.freeze()
    }

    /// The regression that 8e4546290 shipped: `ConnState::Active` is entered on
    /// `svc_serverdata`, while the server still has us `cs_connected` and is pulling
    /// us through "cmd configstrings N K" / "cmd baselines" / "precache" with reliable
    /// stufftexts that each need a prompt reply. Gating the immediate ack on the state
    /// NAME switched it off for that whole pull; under a 24-bot join the server dropped
    /// 10 bots mid-handshake (bare `svc_disconnect`, the `cs_connected` drop shape). So:
    /// Active but no frame yet ⇒ still ack immediately, flushing the queued reply.
    #[test]
    fn active_without_a_frame_still_acks_reliables_immediately() {
        let mut c = active_conn();
        assert!(c.frame.is_none(), "active_conn has parsed no frame yet");
        assert!(!c.spawned());

        // The server's next pull step: a reliable stufftext asking for more.
        let mut w = Writer::new();
        w.write_i32(4 | (1 << 31)); // sequence 4 + reliable
        w.write_i32(3);
        w.write_bytes(&stufftext_payload("cmd configstrings 4242 128\n"));
        let out = c
            .on_recv(&w.freeze())
            .expect("handshake pull: the reply must go out now, not on the next tick");
        assert!(
            out.windows(20).any(|s| s == b"configstrings 4242 1"),
            "the immediate ack carries the queued reply"
        );
    }

    /// Once frames arrive (`spawned()`), a server reliable must NOT trigger a
    /// header-only transmit: vendor's ca_active path acks on the next `clc_move`
    /// (`cl_input.c:757-761` is the ca_connected-only header-only send). A cmd-less
    /// packet here consumes a sequence the server can count as a drop and then replay
    /// the window's filler slot as a real cmd (`sv_user.c:744`) — one tick of movement
    /// executed twice. So: no packet, no sequence step, no window push; the ack rides
    /// the next move's header.
    #[test]
    fn spawned_reliable_is_acked_by_the_next_move_not_a_header_only_packet() {
        let mut c = active_conn();
        c.on_recv(&server_frame(4, 3, &frame_payload(1)));
        assert!(c.spawned(), "a parsed frame is vendor's ca_active");
        let (a, b, d) = (
            cmd(10, 100, 1000, 0),
            cmd(11, 0, 2000, 1),
            cmd(12, 0, -3000, 2),
        );
        c.transmit_cmd(&a).unwrap();
        c.transmit_cmd(&b).unwrap();
        c.transmit_cmd(&d).unwrap();
        assert_eq!(c.cmd_window(), [a, b, d]);

        let before = c.netchan.as_ref().unwrap().outgoing_sequence();
        let out = c.on_recv(&reliable_server_packet(100, 4));
        assert!(out.is_none(), "Active: no header-only ack packet");
        let after = c.netchan.as_ref().unwrap().outgoing_sequence();
        assert_eq!(after, before, "no packet out == no sequence step");
        assert_eq!(c.cmd_window(), [a, b, d], "and therefore no window push");

        // The next move carries the ack: w2 = incoming_sequence (100) with the
        // reliable toggle (bit 31) set, and its triple is the untouched window + cmd.
        let e = cmd(13, 50, 0, 0);
        let seq = c.netchan.as_ref().unwrap().outgoing_sequence();
        let pkt = c.transmit_cmd(&e).expect("active conn transmits");
        let w2 = u32::from_le_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]);
        assert_eq!(
            w2 & !(1 << 31),
            100,
            "next move acks the reliable's sequence"
        );
        assert_eq!(w2 >> 31, 1, "with the reliable toggle flipped");
        let (_, got) = q2proto::parse_clc_move(&pkt[HEADER_LEN..], seq).unwrap();
        assert_eq!(got, [b, d, e], "triple drawn from an un-punched window");
    }

    /// The invariant that breaks SILENTLY if a transmit site is ever added that skips
    /// the window: the sequence advances but the window does not, so the server replays
    /// cmds from before the gap, the checksum still passes, and the visible symptom is
    /// "bot stands still" — a phantom nav bug. So: every site pushes, and a site with
    /// no clc_move REPEATS the newest cmd rather than opening a hole. The one such site
    /// left is the pre-Active immediate ack (vendor's ca_connected header-only send),
    /// exercised here by dropping an Active conn to Connected via stufftext "changing".
    #[test]
    fn connected_reliable_ack_transmit_pushes_by_repeating_newest() {
        let mut c = active_conn();
        let (a, b, d) = (
            cmd(10, 100, 1000, 0),
            cmd(11, 0, 2000, 1),
            cmd(12, 0, -3000, 2),
        );
        c.transmit_cmd(&a).unwrap();
        c.transmit_cmd(&b).unwrap();
        c.transmit_cmd(&d).unwrap();
        assert_eq!(c.cmd_window(), [a, b, d]);

        c.on_recv(&server_frame(4, 3, &stufftext_payload("changing\n")));
        assert_eq!(c.state(), ConnState::Connected);

        let before = c.netchan.as_ref().unwrap().outgoing_sequence();
        let out = c.on_recv(&reliable_server_packet(100, 4));
        assert!(out.is_some(), "Connected: reliables are acked immediately");
        let after = c.netchan.as_ref().unwrap().outgoing_sequence();

        assert_eq!(after, before + 1, "one packet out == one sequence step");
        assert_eq!(
            c.cmd_window(),
            [b, d, d],
            "ack-only transmit advances outgoing_sequence, so the window must advance \
             with it (Δseq == Δpushes) or the next clc_move sends a pre-gap triple"
        );
    }

    /// The Yamagi map-change flow (`sv_init.c:614/654`): stufftext "changing" drops us
    /// to Connected on the live netchan, stufftext "reconnect" queues a reliable "new",
    /// and the fresh serverdata + precache re-queue `begin <new servercount>` — which
    /// requires the `begin_queued` latch to have reset.
    #[test]
    fn map_change_stufftext_rehandshakes_on_live_netchan() {
        let mut c = active_conn();

        // Part 1: "changing" → not Active anymore, netchan kept, frame state dropped.
        c.on_recv(&server_frame(4, 3, &stufftext_payload("changing\n")));
        assert_eq!(c.state(), ConnState::Connected);
        assert!(c.netchan.is_some(), "netchan must survive the map change");
        assert!(c.frame.is_none());
        assert!(!c.begin_queued);

        // Part 2: "reconnect" → the "new" is PENDING (caller-paced, anti-herd), not
        // auto-queued; a keepalive before send_new must carry no reliable payload.
        c.on_recv(&server_frame(5, 3, &stufftext_payload("reconnect\n")));
        assert_eq!(c.state(), ConnState::Connected);
        assert!(c.serverdata.is_none(), "old serverdata cleared");
        assert!(c.rejoin_pending(), "new must wait for the caller's stagger");
        let has_new = |b: &[u8]| b.windows(4).any(|w| w == b"new\0");
        let quiet = c.keepalive().expect("keepalive while holding");
        assert!(!has_new(&quiet), "no \"new\" before send_new");
        // header(8) + qport(2) only — every earlier reliable was acked in active_conn.
        assert_eq!(quiet.len(), 10, "no reliable at all before send_new");
        c.send_new();
        assert!(!c.rejoin_pending());
        let out = c.keepalive().expect("transmit flushing the reliable new");
        assert!(has_new(&out), "reliable new must be in flight");

        // New level's serverdata (servercount 4343) + precache → begin re-queued.
        let mut w = Writer::new();
        w.write_u8(SvcOp::Serverdata.into());
        w.write_i32(34);
        w.write_i32(4343); // new servercount
        w.write_u8(0);
        w.write_string("baseq2");
        w.write_i16(0);
        w.write_string("q2dm2");
        let pkt = server_frame(6, 4, &w.freeze());
        c.on_recv(&pkt);
        assert_eq!(c.state(), ConnState::Active);
        assert_eq!(c.serverdata.as_ref().unwrap().servercount, 4343);
        assert!(!c.begin_queued, "begin waits for the new precache");
        c.on_recv(&server_frame(7, 4, &stufftext_payload("precache 4343\n")));
        assert!(c.begin_queued, "begin re-queued for the new level");
    }

    #[test]
    fn reconnect_restarts_handshake() {
        let mut c = Conn::new(addr(), "qbots", 1);
        c.start();
        c.on_recv(&server_oob("challenge 1 p=34\n"));
        c.on_recv(&server_oob("client_connect\n"));
        assert_eq!(c.state(), ConnState::Connected);

        // server forces a reconnect via an in-band svc_reconnect
        let mut p = Writer::new();
        p.write_u8(SvcOp::Reconnect.into());
        let pkt = server_frame(5, 1, &p.freeze());
        let out = c.on_recv(&pkt);
        assert_eq!(c.state(), ConnState::Connecting);
        // it emits a fresh getchallenge
        assert!(out.is_some() && is_oob(&out.unwrap()));
    }

    /// Plan 75 T1 / F13: a baselined entity that arrives saying nothing but its
    /// `old_origin` must keep its baseline's `modelindex` and `origin`. Before T1 the
    /// client parsed `svc_spawnbaseline` and discarded it, so this decoded to
    /// `modelindex = 0, origin = [0,0,0]` — the symptom recorded without its cause in
    /// `pitfalls.md:807-809` and `brain_notes.md:364-365`.
    #[test]
    fn baselines_are_stored_and_used_as_the_delta_source() {
        let mut c = active_conn();

        // Level load: the baseline block — one message per baseline, no sentinel
        // (`SV_AddBaselines`, `sv_user.c:194-220`).
        c.on_recv(&server_frame(4, 3, &baseline_payload()));
        assert_eq!(c.baselines().get(5).map(|e| e.modelindex), Some(7));

        // A frame in which entity 5 is new to us and carries nothing else.
        c.on_recv(&server_frame(
            5,
            4,
            &mover_frame_payload(100, [8.0, 9.0, 10.0]),
        ));
        let f = c.frame.as_ref().expect("frame decoded");
        let e = f
            .entities
            .iter()
            .find(|e| e.number == 5)
            .expect("entity 5 in the frame");
        assert_eq!(
            e.modelindex, 7,
            "F13: a baselined entity must keep its modelindex"
        );
        assert_eq!(e.origin, [100.0, 200.0, 300.0]);
        assert_eq!(e.old_origin, [8.0, 9.0, 10.0]);

        // A level reset empties the table (CL_ClearState → CL_ClearEntities).
        c.on_recv(&server_frame(6, 5, &stufftext_payload("changing\n")));
        assert!(c.baselines().is_empty());
        assert!(
            c.baselines().get(5).is_none(),
            "a gap reads as no baseline, not as a zeroed state"
        );
    }

    /// The `ServerData` clear is the recovery for a missed `reconnect` stufftext: level
    /// N's baselines must not delta-decode level N+1's frames. Parity:
    /// `CL_ParseServerData` calls `CL_ClearState` first (`cl_parse.c:899`), and the
    /// server sends `serverdata` BEFORE the baseline block, so this can never drop a
    /// live baseline.
    #[test]
    fn serverdata_empties_the_baseline_table() {
        let mut c = active_conn();
        c.on_recv(&server_frame(4, 3, &baseline_payload()));
        assert!(!c.baselines().is_empty());

        // A NEW level's serverdata (servercount 4343) + its precache.
        let mut w = Writer::new();
        w.write_u8(SvcOp::Serverdata.into());
        w.write_i32(34); // protocol
        w.write_i32(4343); // servercount
        w.write_u8(0); // attractloop
        w.write_string("baseq2");
        w.write_i16(0); // playernum
        w.write_string("q2dm3");
        let mut sd = w.freeze().to_vec();
        sd.extend_from_slice(&stufftext_payload("precache 4343\n"));
        c.on_recv(&server_frame(5, 4, &sd));

        assert!(
            c.baselines().is_empty(),
            "a new level's serverdata must drop the previous level's baselines"
        );
    }
}

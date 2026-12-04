//! Parsing server→client (`svc_*`) messages.
//!
//! Handles the connection-phase messages (`serverdata`, `configstring`, `stufftext`,
//! `print`, `disconnect`/`reconnect`/`nop`) and `spawnbaseline`, whose decoded state
//! [`Conn`](`crate::conn::Conn`) keeps as the delta source for entities new to a frame
//! (Plan 75 T1; `sv_entities.c:108-113` sends one relative to `sv.baselines[newnum]`).
//! Everything else — the remaining frame-level ops (`playerinfo`, `packetentities`) and
//! `frame` — comes back as [`SvcEvent::Unhandled`] and stops the caller's parse loop;
//! `svc_frame` is the one `Unhandled` op [`Conn`](`crate::conn::Conn`) decodes itself
//! rather than stopping on.

use q2proto::{DecodeError, EntityState, Reader, SvcOp};

/// Total configstring slots (computed from the CS_* chain in `shared.h:1190-1210`):
/// `CS_GENERAL(1568) + MAX_GENERAL(512) = 2080`.
pub const MAX_CONFIGSTRINGS: usize = 2080;

/// `CS_MODELS` (`shared.h:1203`) — start of the model name table. Entity
/// `modelindex` is 1-based into it, so a model configstring sits at
/// `CS_MODELS + modelindex`. The model range is `CS_MODELS..CS_MODELS +
/// MAX_MODELS` = `32..288`; `CS_SOUNDS` (`shared.h:1204`) begins immediately
/// after it, which is why the bound matters: a sound write must not be
/// mistaken for a model write (see `Conn::model_revision`).
pub const CS_MODELS: usize = 32;

/// `MAX_MODELS` (`shared.h:187`), "sent over the net as bytes" — so the model
/// configstring range is exactly `CS_MODELS..CS_MODELS + MAX_MODELS`.
pub const MAX_MODELS: usize = 256;

/// `svc_serverdata` payload — parsed from `CL_ParseServerData` (`cl_parse.c:887`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerData {
    pub protocol: i32,
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    /// Our client/entity number (`-1` means a cinematic, not a level).
    pub playernum: i16,
    pub levelname: String,
}

impl ServerData {
    /// Read a `svc_serverdata` body (the opcode has already been consumed).
    pub fn read(r: &mut Reader) -> Result<Self, DecodeError> {
        let protocol = r.read_i32()?;
        let servercount = r.read_i32()?;
        let attractloop = r.read_u8()? != 0;
        let gamedir = r.read_string()?;
        let playernum = r.read_i16()?;
        let levelname = r.read_string()?;
        Ok(Self {
            protocol,
            servercount,
            attractloop,
            gamedir,
            playernum,
            levelname,
        })
    }
}

/// The server's configstring table (models, sounds, statusbar, player skins, …).
#[derive(Debug, Clone, Default)]
pub struct ConfigStrings {
    slots: Vec<String>,
}

impl ConfigStrings {
    /// `svc_configstring` body: a short index + a NUL-terminated string.
    pub fn set_from_reader(&mut self, r: &mut Reader) -> Result<(usize, String), DecodeError> {
        let index = r.read_i16()?;
        if !(0..MAX_CONFIGSTRINGS as i16).contains(&index) {
            return Err(DecodeError::Invalid("configstring index"));
        }
        let value = r.read_string()?;
        let index = index as usize;
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, String::new);
        }
        self.slots[index] = value.clone();
        Ok((index, value))
    }

    /// Look up a configstring by index.
    pub fn get(&self, index: usize) -> Option<&str> {
        self.slots.get(index).map(String::as_str)
    }

    /// Store a configstring by index (out of range is dropped).
    pub fn set(&mut self, index: usize, value: impl Into<String>) {
        if index >= MAX_CONFIGSTRINGS {
            return;
        }
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, String::new);
        }
        self.slots[index] = value.into();
    }

    /// Iterate over all (index, value) pairs.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &str)> {
        self.slots.iter().enumerate().filter_map(|(i, s)| {
            if s.is_empty() {
                None
            } else {
                Some((i, s.as_str()))
            }
        })
    }
}

/// One parsed `svc_*` message.
#[derive(Debug, Clone)]
pub enum SvcEvent {
    ServerData(ServerData),
    ConfigString {
        index: usize,
        value: String,
    },
    StuffText(String),
    Print {
        level: u8,
        text: String,
    },
    Disconnect,
    Reconnect,
    /// `svc_spawnbaseline`: one full entity state, delta'd from zero
    /// (`CL_ParseBaseline`, `cl_parse.c:956-966`). The caller stores it as the delta
    /// source for entities new to a frame — the server omits every field of a new
    /// entity that still equals its baseline (`sv_entities.c:108-113`).
    Spawnbaseline(EntityState),
    Nop,
    /// An opcode we don't decode here (frame/playerinfo/packetentities/sound/…) — stop
    /// parsing this payload here. Carries the raw opcode byte. `svc_frame` is the one op
    /// the caller decodes instead of stopping on.
    Unhandled(u8),
}

/// Parse one `svc_*` message from the reader, advancing past it when fully handled.
pub fn parse_message(r: &mut Reader) -> Result<SvcEvent, DecodeError> {
    let raw = r.read_u8()?;
    let op = match SvcOp::from_u8(raw) {
        Some(op) => op,
        None => return Ok(SvcEvent::Unhandled(raw)),
    };
    Ok(match op {
        SvcOp::Nop => SvcEvent::Nop,
        SvcOp::Disconnect => SvcEvent::Disconnect,
        SvcOp::Reconnect => SvcEvent::Reconnect,
        SvcOp::Print => {
            let level = r.read_u8()?;
            let text = r.read_string()?;
            SvcEvent::Print { level, text }
        }
        SvcOp::Stufftext => {
            // The server's lines are `\n`-terminated; strip a trailing newline.
            let mut s = r.read_string()?;
            while s.ends_with('\n') {
                s.pop();
            }
            SvcEvent::StuffText(s)
        }
        SvcOp::Serverdata => SvcEvent::ServerData(ServerData::read(r)?),
        SvcOp::Configstring => {
            // index/value read together; the table isn't owned here, so return raw.
            // (We read it to advance the cursor; callers store via ConfigStrings.)
            let index = r.read_i16()?;
            let value = r.read_string()?;
            SvcEvent::ConfigString {
                index: index.max(0) as usize,
                value,
            }
        }
        SvcOp::Spawnbaseline => {
            // A full state, delta'd from zero (`CL_ParseBaseline`, `cl_parse.c:956-966`).
            // The frame decoder needs it: the server omits every field of a new entity
            // that still equals its baseline (`sv_entities.c:108-113`).
            //
            // No end sentinel to handle. `SV_AddBaselines` writes ONE opcode byte per
            // baseline (`sv_user.c:194-195`) and then a `svc_stufftext` — `precache N`
            // when the batch fit, `cmd baselines N i` when it did not (`:213-220`) — so
            // each baseline is one message and this loop sees them one at a time, exactly
            // as the discarded version did. Index 0 is never sent: `SV_CreateBaseline`
            // starts at `entnum = 1` (`sv_init.c:161`), which leaves `sv.baselines[0]`
            // zeroed and the `modelindex || sound || effects` filter skipping it.
            let null = EntityState::default();
            let (number, bits) = EntityState::parse_bits(r)?;
            SvcEvent::Spawnbaseline(EntityState::read_delta(r, &null, number, bits)?)
        }
        // Sound, frame, and other non-handshake ops stop the parse loop.
        other => {
            let _ = other;
            SvcEvent::Unhandled(raw)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use q2proto::Writer;

    fn reader_of(bytes: &[u8]) -> Reader<'_> {
        Reader::new(bytes)
    }

    #[test]
    fn parses_serverdata() {
        let mut w = Writer::new();
        w.write_i32(34); // protocol
        w.write_i32(1234); // servercount
        w.write_u8(0); // attractloop
        w.write_string("baseq2");
        w.write_i16(0); // playernum
        w.write_string("q2dm1");
        let b = w.freeze();
        let mut r = reader_of(&b);
        let sd = ServerData::read(&mut r).unwrap();
        assert_eq!(sd.protocol, 34);
        assert_eq!(sd.servercount, 1234);
        assert!(!sd.attractloop);
        assert_eq!(sd.gamedir, "baseq2");
        assert_eq!(sd.playernum, 0);
        assert_eq!(sd.levelname, "q2dm1");
    }

    #[test]
    fn parses_configstring_and_stores() {
        // opcode + short index + string
        let mut w = Writer::new();
        w.write_u8(SvcOp::Configstring.into());
        w.write_i16(32); // CS_MODELS
        w.write_string("maps/q2dm1.bsp");
        let b = w.freeze();
        let mut r = reader_of(&b);
        let ev = parse_message(&mut r).unwrap();
        match ev {
            SvcEvent::ConfigString { index, value } => {
                assert_eq!(index, 32);
                assert_eq!(value, "maps/q2dm1.bsp");
            }
            other => panic!("unexpected {other:?}"),
        }

        // store into the table
        let mut cs = ConfigStrings::default();
        let mut r2 = reader_of(&b[1..]); // skip opcode
        let (idx, val) = cs.set_from_reader(&mut r2).unwrap();
        assert_eq!(idx, 32);
        assert_eq!(val, "maps/q2dm1.bsp");
        assert_eq!(cs.get(32), Some("maps/q2dm1.bsp"));
    }

    #[test]
    fn parses_stufftext_and_strips_newline() {
        let mut w = Writer::new();
        w.write_u8(SvcOp::Stufftext.into());
        w.write_string("precache\n");
        let b = w.freeze();
        let mut r = reader_of(&b);
        match parse_message(&mut r).unwrap() {
            SvcEvent::StuffText(s) => assert_eq!(s, "precache"),
            other => panic!("unexpected {other:?}"),
        }
    }

    /// `svc_spawnbaseline` carries a FULL state, delta'd from zero
    /// (`CL_ParseBaseline`, `cl_parse.c:956-966`). Plan 75 T1 stopped discarding it:
    /// the frame decoder needs it as the delta source for entities new to a frame.
    ///
    /// Wire bytes for entity 5, `modelindex = 7`, `origin = (100,200,300)`.
    /// `bits = U_MODEL | U_ORIGIN1 | U_ORIGIN2 | U_ORIGIN3 = 0xA03`; bit 11 needs one
    /// MOREBITS byte (`movemsg.c:363-366`), so the prefix is `0x83, 0x0a`. No
    /// `U_NUMBER16`, so the number is a byte. The fields then follow in
    /// [`EntityState::read_delta`]'s read order: model, origin1, origin2, origin3.
    #[test]
    fn parses_print_level_and_text() {
        // opcode + level byte + string (`svc_print`, common.h:199 enum). The
        // level is what lets consumers gate on death prints — it rides PRINT_MEDIUM
        // (`shared.h:195`; deaths at `game/player/client.c:495,586,608`). Pin the
        // wire byte against the named constant so brain's gate tests can use the
        // names without re-declaring the value (a test-local alias would keep
        // passing if prod drifted).
        let mut w = Writer::new();
        w.write_u8(SvcOp::Print.into());
        w.write_u8(q2proto::PRINT_MEDIUM);
        w.write_string("bot1 was railed by bot2\n");
        let b = w.freeze();
        let mut r = reader_of(&b);
        match parse_message(&mut r).unwrap() {
            SvcEvent::Print { level, text } => {
                assert_eq!(level, q2proto::PRINT_MEDIUM);
                assert_eq!(text, "bot1 was railed by bot2\n");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn parses_spawnbaseline_as_a_full_state() {
        use q2proto::ops::{U_MODEL, U_ORIGIN1, U_ORIGIN2, U_ORIGIN3};
        let bits = U_MODEL | U_ORIGIN1 | U_ORIGIN2 | U_ORIGIN3;
        assert_eq!(
            bits, 0xA03,
            "the hand-written prefix below assumes these bits"
        );

        let mut w = Writer::new();
        w.write_u8(SvcOp::Spawnbaseline as u8);
        w.write_u8(0x83); // U_MOREBITS1 | U_ORIGIN2 | U_ORIGIN1
        w.write_u8(0x0a); // U_MODEL (bit 11)
        w.write_u8(5); // entity number
        w.write_u8(7); // U_MODEL → modelindex
        w.write_coord(100.0); // U_ORIGIN1
        w.write_coord(200.0); // U_ORIGIN2
        w.write_coord(300.0); // U_ORIGIN3
        let b = w.freeze();

        let mut r = reader_of(&b);
        match parse_message(&mut r).unwrap() {
            SvcEvent::Spawnbaseline(es) => {
                assert_eq!(es.number, 5);
                assert_eq!(es.modelindex, 7);
                assert_eq!(es.origin, [100.0, 200.0, 300.0]);
                assert_eq!(es.event, 0, "no U_EVENT on the wire");
            }
            other => panic!("expected Spawnbaseline, got {other:?}"),
        }
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn unhandled_frame_stops_after_opcode() {
        // svc_frame is out of scope for the handshake → Unhandled, cursor right after op.
        let mut w = Writer::new();
        w.write_u8(SvcOp::Frame.into());
        w.write_i32(1); // serverframe (unread)
        let b = w.freeze();
        let mut r = reader_of(&b);
        match parse_message(&mut r).unwrap() {
            SvcEvent::Unhandled(op) => assert_eq!(op, SvcOp::Frame as u8),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(r.pos(), 1); // only the opcode consumed
    }
}

//! `svc_frame` — a decoded server snapshot (our player state + world entities).
//!
//! Ports `CL_ParseFrame` (`cl_parse.c:739`): reads the frame header, `areabits`, the
//! `svc_playerinfo`+`player_state`, and the `svc_packetentities` merge loop
//! (`CL_ParsePacketEntities:363`). Folds Plan 04 T2 (ring + header) and T3 (snapshot).

use crate::entitystate::EntityState;
use crate::ops::{SvcOp, MAX_EDICTS, UPDATE_BACKUP, UPDATE_MASK, U_REMOVE};
use crate::playerstate::PlayerState;
use crate::{DecodeError, Reader};

/// One server snapshot. `entities` is the full visible set for this frame (merged).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub serverframe: i32,
    pub deltaframe: i32,
    pub valid: bool,
    pub playerstate: PlayerState,
    pub entities: Vec<EntityState>,
}

impl Frame {
    /// Seconds spanned by entity `e`'s `old_origin → origin` delta, so
    /// `(origin - old_origin) / velocity_dt_for(e)` is its measured velocity (non-players
    /// only — a player's `old_origin` always equals its `origin`, see
    /// [`EntityState::old_origin_explicit`]).
    ///
    /// Two cases, decided per ENTITY, not per frame:
    /// - `old_origin_explicit`: the server sent its own `s.old_origin`, which is exactly
    ///   one server tick old (`g_main.c:453`) regardless of the delta gap. Every entity of
    ///   an uncompressed frame (`deltaframe <= 0`) and every entity entering the PVS is in
    ///   this case, so dividing those by the frame gap under-reports (a rocket entering
    ///   view on a 2-frame gap would read 350 u/s).
    /// - otherwise the client filled `old_origin` from the delta source, and the span is
    ///   `serverframe - deltaframe` ticks; dividing by a single tick inflates it `gap`×
    ///   (a 300 u/s strafe reads 900). Clamped to 5 ticks — past that the delta is stale
    ///   and perception's velocity cap zeroes it anyway.
    pub fn velocity_dt_for(&self, e: &EntityState) -> f32 {
        const TICK: f32 = 0.1;
        if e.old_origin_explicit || self.deltaframe <= 0 {
            return TICK;
        }
        let gap = (self.serverframe - self.deltaframe).max(1);
        (gap as f32 * TICK).clamp(TICK, 0.5) // 0.5 cap = 5 ticks, under UPDATE_BACKUP/2
    }
}

/// A ring of `UPDATE_BACKUP` frames for delta decoding, indexed `serverframe & UPDATE_MASK`.
#[derive(Debug, Clone)]
pub struct FrameRing {
    frames: Vec<Frame>,
}

impl FrameRing {
    pub fn new() -> Self {
        Self {
            frames: (0..UPDATE_BACKUP).map(|_| Frame::default()).collect(),
        }
    }

    /// Borrow the frame slot for `serverframe` (may be stale — check `.valid`/`.serverframe`).
    pub fn get(&self, serverframe: i32) -> &Frame {
        &self.frames[(serverframe as usize) & UPDATE_MASK]
    }

    /// Store a freshly parsed frame in its ring slot.
    pub fn store(&mut self, frame: Frame) {
        let idx = (frame.serverframe as usize) & UPDATE_MASK;
        self.frames[idx] = frame;
    }
}

impl Default for FrameRing {
    fn default() -> Self {
        Self::new()
    }
}

// ============================== spawn baselines ================================

/// The server's spawn baselines: one full [`EntityState`] per edict, delivered as
/// `svc_spawnbaseline` messages in the level-load reliable block, before `precache`.
///
/// Port of `cl_entities[n].baseline`. [`CL_ParseBaseline`] (`cl_parse.c:956-966`) is
/// `CL_ParseEntityBits` + `CL_AllocEntity(newnum)` + `CL_ParseDelta(NULL,
/// &ent->baseline, newnum, bits)` — a full state decoded from zero.
///
/// The frame decoder needs them. The server creates a baseline for every in-use edict
/// with a model, sound or effect (`SV_CreateBaseline`, `sv_init.c:155-186`) and sends a
/// *new* entity as a delta **from its baseline** (`sv_entities.c:108-113`:
/// `(newnum < sv.numbaselines) ? &sv.baselines[newnum] : NULL`), so every field still
/// equal to the baseline is left off the wire. Decoding such an entity from
/// [`EntityState::default`] instead yields `modelindex = 0, origin = [0,0,0]` — the symptom
/// recorded (then, without its cause) in `context/pitfalls.md` ("func_train deck height ≠
/// brush bbox top") and `context/brain_notes.md` (2026-06-19, QUAD REACHED); the pitfalls
/// entry now records the post-T1 truth (movers DO carry their modelindex), and the
/// 2026-12-05 brain_notes section supersedes the 2026-06-19 bullet.
///
/// A number with no stored baseline is therefore **not** an error: above
/// `sv.numbaselines` the server itself passes `NULL` as the delta source
/// (`sv_entities.c:112`), so `None` → [`EntityState::default`] is exact parity, not a
/// tolerance.
///
/// Backed by a lazily grown `Vec`, like the reference client's own
/// `Z_Realloc(NextPow2gt(entnum))` (`cl_main.c:137-144`) — not a fixed
/// `[Option<EntityState>; MAX_EDICTS]`. Growth is bounded at [`MAX_EDICTS`]: a
/// legitimate `sv.numbaselines` never exceeds it, and numbers at or above it are
/// ignored so a malformed stream cannot drive a multi-megabyte allocation per
/// connection (`parse_bits` yields a signed 16-bit number, so unbounded growth would
/// be ~3 MB per `Conn`). [`Baselines::set`] runs once per baseline during level load,
/// never in the frame loop; [`Baselines::get`] is the per-frame call and allocates
/// nothing. [`Baselines::clear`] keeps the capacity, so a level's high-water mark
/// survives a map change — bounded by the same cap, and one alloc per level either way.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Baselines {
    ents: Vec<Option<EntityState>>,
}

impl Baselines {
    /// An empty table: every entity decodes from zero, as before baselines existed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Store the baseline just decoded for `e.number`.
    ///
    /// A negative number is ignored: `CL_AllocEntity` returns `NULL` for it and the
    /// reference client decodes into a discarded dummy (`cl_main.c:128-147`,
    /// `cl_parse.c:297-302`). Numbers at or above [`MAX_EDICTS`] are ignored for the
    /// bound described on [`Baselines`].
    pub fn set(&mut self, e: &EntityState) {
        let n = e.number;
        if !(0..MAX_EDICTS).contains(&n) {
            return;
        }
        let idx = n as usize;
        if self.ents.len() <= idx {
            self.ents.resize(idx + 1, None);
        }
        self.ents[idx] = Some(e.clone());
    }

    /// The baseline for `number`, or `None` when none is stored — including a number
    /// outside `0..MAX_EDICTS`, which the server treats as `NULL` too.
    pub fn get(&self, number: i32) -> Option<&EntityState> {
        let slot = usize::try_from(number)
            .ok()
            .and_then(|i| self.ents.get(i))?
            .as_ref()?;
        debug_assert_eq!(
            slot.number, number,
            "a baseline must be stored at the index of its own entity number"
        );
        Some(slot)
    }

    /// Drop the whole table. A new level's baselines replace the old one: the
    /// reference client frees `cl_entities` outright in `CL_ClearState`
    /// (`cl_main.c:394-405`), which `CL_ParseServerData` calls first (`cl_parse.c:899`).
    pub fn clear(&mut self) {
        self.ents.clear();
    }

    /// `true` when no baseline is stored. **Not** a "the level loaded its baselines"
    /// check — a table can be non-empty and still miss the entity you are looking for.
    pub fn is_empty(&self) -> bool {
        self.ents.is_empty()
    }
}

/// `CL_ParsePacketEntities(oldframe, newframe)`: decode the entity merge loop, terminated
/// by a zero entity number. `old` is one of three delta sources — the matching entity of
/// a held frame, that entity's spawn baseline from `baselines`, or a zeroed state when
/// it has none (`sv_entities.c:108-113`).
pub fn parse_packet_entities(
    r: &mut Reader,
    old: Option<&[EntityState]>,
    baselines: &Baselines,
) -> Result<Vec<EntityState>, DecodeError> {
    let old_ents = old.unwrap_or(&[]);
    let mut out: Vec<EntityState> = Vec::new();
    let mut old_idx = 0usize;

    loop {
        let (newnum, bits) = EntityState::parse_bits(r)?;
        if newnum == 0 {
            break; // end sentinel
        }
        if newnum < 0 {
            return Err(DecodeError::Invalid("entity number"));
        }

        // Copy unchanged old entities (oldnum < newnum) straight through. The server
        // omitted them precisely because NOTHING changed, so last-motion == now:
        // stamp `old_origin = origin` so the carry-through reads as stationary
        // instead of replaying whatever stale delta the clone happened to carry.
        while old_idx < old_ents.len() && old_ents[old_idx].number < newnum {
            // The vendor's carry-through is `CL_DeltaEntity(newframe, oldnum, oldstate,
            // /*bits=*/0)` (`cl_parse.c:427`, and `:528` for the trailing loop), and
            // `CL_ParseDelta` with `bits = 0` always takes `else { to->event = 0; }`
            // (`cl_parse.c:272-279`) — it has no early-out, so every carry-through
            // zeroes the event. Cloning instead would replay the previous frame's.
            let mut e = old_ents[old_idx].clone();
            e.old_origin = e.origin;
            e.old_origin_explicit = false; // client-filled, and a zero delta anyway
            e.event = 0;
            out.push(e);
            old_idx += 1;
        }

        // Delta source: the matching old entity, else this entity's spawn baseline
        // (`sv_entities.c:108-113` sends a new entity relative to `sv.baselines[newnum]`;
        // `cl_parse.c:501-513` decodes against it), else zero when it has none — which is
        // what the server sends too, above `sv.numbaselines` (`sv_entities.c:112`).
        let from = if old_idx < old_ents.len() && old_ents[old_idx].number == newnum {
            let e = old_ents[old_idx].clone();
            old_idx += 1;
            e
        } else {
            baselines.get(newnum).cloned().unwrap_or_default()
        };

        if bits & U_REMOVE != 0 {
            // Removed from this frame — already consumed the old slot; emit nothing.
            continue;
        }

        out.push(EntityState::read_delta(r, &from, newnum, bits)?);
    }

    // Any trailing old entities are unchanged: same stationary carry-through as above,
    // event included (`cl_parse.c:528` → `:272-279`).
    while old_idx < old_ents.len() {
        let mut e = old_ents[old_idx].clone();
        e.old_origin = e.origin;
        e.old_origin_explicit = false;
        e.event = 0;
        out.push(e);
        old_idx += 1;
    }

    Ok(out)
}

/// `CL_ParseFrame`: parse the frame body (the `svc_frame` opcode has been consumed)
/// using `ring` to resolve the delta source and `baselines` for entities new to it.
pub fn parse_frame(
    r: &mut Reader,
    ring: &FrameRing,
    baselines: &Baselines,
) -> Result<Frame, DecodeError> {
    let serverframe = r.read_i32()?;
    let deltaframe = r.read_i32()?;
    let _surpress_count = r.read_u8()?;

    // areabits: length byte + that many bytes.
    let areabits_len = r.read_u8()?;
    r.skip(areabits_len as usize)?;

    // Resolve the delta source (None → uncompressed baseline).
    let (old, valid) = match deltaframe <= 0 {
        true => (None, true),
        false => {
            let cand = ring.get(deltaframe);
            let ok = cand.valid && cand.serverframe == deltaframe;
            (ok.then_some(cand), ok)
        }
    };

    // svc_playerinfo + player_state
    let pi_op = r.read_u8()?;
    if SvcOp::from_u8(pi_op) != Some(SvcOp::Playerinfo) {
        return Err(DecodeError::Invalid("expected svc_playerinfo"));
    }
    let playerstate = PlayerState::read_delta(r, old.map(|f| &f.playerstate))?;

    // svc_packetentities + entity loop
    let pe_op = r.read_u8()?;
    if !matches!(
        SvcOp::from_u8(pe_op),
        Some(SvcOp::Packetentities) | Some(SvcOp::Deltapacketentities)
    ) {
        return Err(DecodeError::Invalid("expected svc_packetentities"));
    }
    let entities = parse_packet_entities(r, old.map(|f| f.entities.as_slice()), baselines)?;

    Ok(Frame {
        serverframe,
        deltaframe,
        valid,
        playerstate,
        entities,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Writer;

    /// Build a minimal frame body: header + empty areabits + playerinfo(null ps) +
    /// packetentities(end sentinel only).
    fn minimal_frame_body(serverframe: i32, deltaframe: i32) -> Vec<u8> {
        let mut w = Writer::new();
        w.write_i32(serverframe);
        w.write_i32(deltaframe);
        w.write_u8(0); // surpressCount
        w.write_u8(0); // areabits len = 0
        w.write_u8(SvcOp::Playerinfo as u8);
        // player_state: flags=0 (no fields) + stats bitmask=0
        w.write_i16(0);
        w.write_i32(0);
        w.write_u8(SvcOp::Packetentities as u8);
        // terminator: server writes MSG_WriteShort(0) = 2 zero bytes (bits=0, number=0)
        w.write_u8(0);
        w.write_u8(0);
        w.freeze().to_vec()
    }

    /// Encode one entity delta the way `MSG_WriteDeltaEntity` does: the `U_*` bits as a
    /// MOREBITS-chained prefix, then the entity number (byte, or short under
    /// `U_NUMBER16`), then the flagged fields in [`EntityState::read_delta`]'s read
    /// order. `body` writes exactly the fields `bits` flags.
    ///
    /// The prefix mirrors the vendor's all-at-once rule (`movemsg.c:352-368`): the
    /// highest bit set decides how many MOREBITS flags go in. (Chaining them per byte
    /// is provably equivalent — MOREBITS1 iff any bit >= 8, MOREBITS2 iff any bit >= 16,
    /// MOREBITS3 iff any bit >= 24 — but mirroring the source keeps a fixture from
    /// carrying a prefix no server would emit.)
    fn write_entity_delta(
        w: &mut Writer,
        bits_in: u32,
        number: i32,
        body: impl FnOnce(&mut Writer),
    ) {
        use crate::ops::{U_MOREBITS1, U_MOREBITS2, U_MOREBITS3, U_NUMBER16};
        let extra = if bits_in & 0xff00_0000 != 0 {
            3
        } else if bits_in & 0x00ff_0000 != 0 {
            2
        } else if bits_in & 0x0000_ff00 != 0 {
            1
        } else {
            0
        };
        let mut bits = bits_in;
        if extra == 3 {
            bits |= U_MOREBITS3 | U_MOREBITS2 | U_MOREBITS1;
        } else if extra == 2 {
            bits |= U_MOREBITS2 | U_MOREBITS1;
        } else if extra == 1 {
            bits |= U_MOREBITS1;
        }
        w.write_u8((bits & 0xff) as u8);
        for shift in [8u32, 16, 24].into_iter().take(extra) {
            w.write_u8(((bits >> shift) & 0xff) as u8);
        }
        if bits & U_NUMBER16 != 0 {
            w.write_i16(number as i16);
        } else {
            w.write_u8(number as u8);
        }
        body(w);
    }

    /// F13 (Plan 75 T1): the server deltas a NEW entity from its spawn baseline
    /// (`sv_entities.c:108-113`) and omits every field that still equals it, so the
    /// baseline must be the decode source. A map-placed item that has not moved since
    /// level start arrives carrying nothing but its server-stamped `old_origin`
    /// (`movemsg.c:348-351` sets `U_OLDORIGIN` whenever `newentity` is true).
    #[test]
    fn new_entity_decodes_from_baseline() {
        use crate::ops::U_OLDORIGIN;
        let mut baselines = Baselines::new();
        baselines.set(&EntityState {
            number: 5,
            modelindex: 7,
            origin: [100.0, 200.0, 300.0],
            ..Default::default()
        });

        let mut w = Writer::new();
        write_entity_delta(&mut w, U_OLDORIGIN, 5, |w| w.write_pos([-1.0, -2.0, -3.0]));
        w.write_u8(0); // end sentinel: MSG_WriteShort(0)
        w.write_u8(0);
        let b = w.freeze();

        let mut r = Reader::new(&b);
        let out = parse_packet_entities(&mut r, None, &baselines).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].number, 5);
        assert_eq!(
            out[0].modelindex, 7,
            "modelindex must come from the baseline, not from zero"
        );
        assert_eq!(
            out[0].origin,
            [100.0, 200.0, 300.0],
            "origin must come from the baseline, not from zero"
        );
        assert_eq!(out[0].old_origin, [-1.0, -2.0, -3.0]);
        assert!(out[0].old_origin_explicit);
        assert_eq!(
            r.remaining(),
            0,
            "the end sentinel must be consumed exactly"
        );
    }

    /// `sv_entities.c:112` passes `NULL` as the delta source above `sv.numbaselines`, so
    /// "no baseline stored" must stay today's behaviour: decode from zero. Pins the
    /// fallback so a later pass cannot turn it into a panic or a wrong-entity read.
    #[test]
    fn new_entity_without_baseline_decodes_from_zero() {
        use crate::ops::U_OLDORIGIN;
        let mut w = Writer::new();
        write_entity_delta(&mut w, U_OLDORIGIN, 5, |w| w.write_pos([1.0, 2.0, 3.0]));
        w.write_u8(0);
        w.write_u8(0);
        let b = w.freeze();

        let mut r = Reader::new(&b);
        let out = parse_packet_entities(&mut r, None, &Baselines::new()).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].modelindex, 0);
        assert_eq!(out[0].origin, [0.0, 0.0, 0.0]);
        assert_eq!(out[0].old_origin, [1.0, 2.0, 3.0]);
    }

    /// Regression guard: an entity present in the held frame must still delta from THAT
    /// entity, never from its baseline — otherwise a refactor could silently prefer
    /// baselines and lose mid-frame updates (a moving plat would snap back to its spawn
    /// origin every frame).
    #[test]
    fn entity_in_old_frame_deltas_from_the_old_frame_not_its_baseline() {
        use crate::ops::U_MODEL;
        let mut baselines = Baselines::new();
        baselines.set(&EntityState {
            number: 5,
            modelindex: 7,
            origin: [10.0, 20.0, 30.0],
            ..Default::default()
        });
        let old = EntityState {
            number: 5,
            modelindex: 9,
            origin: [10.0, 20.0, 30.0],
            ..Default::default()
        };

        let mut w = Writer::new();
        write_entity_delta(&mut w, U_MODEL, 5, |w| w.write_u8(11));
        w.write_u8(0);
        w.write_u8(0);
        let b = w.freeze();

        let mut r = Reader::new(&b);
        let out =
            parse_packet_entities(&mut r, Some(std::slice::from_ref(&old)), &baselines).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].modelindex, 11, "the wire wins over both sources");
        assert_eq!(
            out[0].origin,
            [10.0, 20.0, 30.0],
            "an omitted field comes from the old entity, never from the baseline"
        );
    }

    /// `CL_AllocEntity` returns `NULL` outside `0..=MAX_CL_ENTNUM` (`cl_main.c:128-147`)
    /// and the reference client decodes into a discarded dummy (`cl_parse.c:297-302`);
    /// [`MAX_EDICTS`] bounds OUR table so a malformed stream cannot drive a multi-megabyte
    /// allocation per connection. A gap must read as "no baseline".
    #[test]
    fn baseline_table_ignores_out_of_range_numbers_and_has_gaps() {
        let mut b = Baselines::new();
        b.set(&EntityState {
            number: -1,
            ..Default::default()
        });
        b.set(&EntityState {
            number: MAX_EDICTS,
            ..Default::default()
        });
        b.set(&EntityState {
            number: i32::MAX,
            ..Default::default()
        });
        assert!(
            b.is_empty(),
            "out-of-range numbers must not grow the table at all"
        );
        assert!(b.get(-1).is_none());
        assert!(b.get(MAX_EDICTS).is_none());

        b.set(&EntityState {
            number: 5,
            modelindex: 7,
            ..Default::default()
        });
        assert!(!b.is_empty());
        assert_eq!(b.get(5).map(|e| e.modelindex), Some(7));
        assert!(
            b.get(4).is_none() && b.get(6).is_none(),
            "a gap reads as none"
        );

        b.clear();
        assert!(b.is_empty());
        assert!(b.get(5).is_none());
    }

    /// N12 (Plan 75 T2): the server omitted a carried-through entity because NOTHING
    /// changed, so it has no event this frame. The vendor gets this for free — its
    /// carry-through is `CL_DeltaEntity(newframe, oldnum, oldstate, /*bits=*/0)` at
    /// `cl_parse.c:427` (inner) and `:528` (trailing), and `CL_ParseDelta` with
    /// `bits = 0` always reaches `else { to->event = 0; }` at `:272-279` because
    /// `CL_DeltaEntity` has no early-out. Cloning the old state instead replays the
    /// previous frame's event, which would make any future `EV_ITEM_RESPAWN` reader
    /// double-fire an event from many frames ago on an entity the server has not
    /// mentioned since.
    ///
    /// One fixture exercises BOTH loops, which are disjoint: old entities 2 and 7, wire
    /// entity 5. The inner loop (`number < newnum`) carries 2, entity 5 decodes from the
    /// wire, the trailing loop carries 7 — and asserting the number sequence pins that
    /// each loop stops at the right place. The distinct event values localise a failure
    /// to one loop.
    #[test]
    fn carried_through_entities_do_not_keep_an_event() {
        use crate::ops::{U_EVENT, U_MODEL};
        // `entity_event_t` (`shared.h:1218-1228`): EV_NONE 0, EV_ITEM_RESPAWN 1,
        // EV_FOOTSTEP 2, EV_FALLSHORT 3. q2proto has no enum for it; the literals below
        // carry the names so the numbers mean something.
        const EV_ITEM_RESPAWN: i32 = 1;
        const EV_FOOTSTEP: i32 = 2;
        const EV_FALLSHORT: i32 = 3;

        let old = [
            EntityState {
                number: 2,
                event: EV_ITEM_RESPAWN,
                modelindex: 7,
                origin: [10.0, 20.0, 30.0],
                ..Default::default()
            },
            EntityState {
                number: 7,
                event: EV_FOOTSTEP,
                modelindex: 8,
                origin: [70.0, 80.0, 90.0],
                ..Default::default()
            },
        ];

        // The wire: entity 5 carrying `U_MODEL | U_EVENT` — modelindex 11, event
        // EV_FALLSHORT. A delta'd entity MUST keep its event; only carry-through zeroes
        // it, and without this positive assertion a blanket zeroing would pass.
        let mut w = Writer::new();
        write_entity_delta(&mut w, U_MODEL | U_EVENT, 5, |w| {
            w.write_u8(11); // U_MODEL → modelindex
            w.write_u8(EV_FALLSHORT as u8); // U_EVENT → event
        });
        w.write_u8(0); // end sentinel: MSG_WriteShort(0)
        w.write_u8(0);
        let b = w.freeze();

        let mut r = Reader::new(&b);
        let out = parse_packet_entities(&mut r, Some(&old), &Baselines::new()).unwrap();

        // Inner carry, wire delta, trailing carry — both loops fired, in order.
        let nums: Vec<i32> = out.iter().map(|e| e.number).collect();
        assert_eq!(nums, vec![2, 5, 7]);

        assert_eq!(
            out[0].event, 0,
            "the INNER carry-through must zero the event (was {EV_ITEM_RESPAWN})"
        );
        assert_eq!(
            out[2].event, 0,
            "the TRAILING carry-through must zero the event (was {EV_FOOTSTEP})"
        );
        assert_eq!(
            out[1].event, EV_FALLSHORT,
            "a wire U_EVENT must survive the delta path"
        );
        assert_eq!(out[1].modelindex, 11);

        // Carry-through changes ONLY `old_origin` / `old_origin_explicit` / `event`:
        // everything else is the clone, field for field (`EntityState` derives PartialEq).
        // This is the guard a future third reset field would trip.
        assert_eq!(
            out[0],
            EntityState {
                event: 0,
                old_origin: [10.0, 20.0, 30.0],
                ..old[0].clone()
            },
            "inner carry-through must touch only old_origin / old_origin_explicit / event"
        );
        assert_eq!(
            out[2],
            EntityState {
                event: 0,
                old_origin: [70.0, 80.0, 90.0],
                ..old[1].clone()
            },
            "trailing carry-through must touch only old_origin / old_origin_explicit / event"
        );
    }

    /// `U_OLDORIGIN` on the wire marks `old_origin` as the server's one-tick value;
    /// a client-filled delta and a carry-through must NOT carry that mark, and
    /// `velocity_dt_for` keys on it: 1 tick when set, the frame gap otherwise.
    #[test]
    fn old_origin_explicit_tracks_the_wire_bit_and_sets_the_span() {
        use crate::ops::U_OLDORIGIN;
        let from = EntityState {
            number: 2,
            origin: [100.0, 0.0, 0.0],
            old_origin_explicit: true, // stale mark from a previous update
            ..Default::default()
        };
        // Explicit: the wire carries old_origin.
        let mut w = Writer::new();
        w.write_pos([90.0, 0.0, 0.0]);
        let b = w.freeze();
        let mut r = Reader::new(&b);
        let explicit = EntityState::read_delta(&mut r, &from, 2, U_OLDORIGIN).unwrap();
        assert!(explicit.old_origin_explicit);
        assert_eq!(explicit.old_origin, [90.0, 0.0, 0.0]);
        // Client-filled: no bit → old_origin = from.origin, mark cleared despite `from`.
        let mut r = Reader::new(&[]);
        let filled = EntityState::read_delta(&mut r, &from, 2, 0).unwrap();
        assert!(
            !filled.old_origin_explicit,
            "must not inherit the previous update's mark"
        );
        assert_eq!(filled.old_origin, from.origin);
        // Carry-through (unchanged entity omitted by the server): stationary, not explicit.
        let mut b = Writer::new();
        b.write_i16(0); // end sentinel: bits=0, number=0
        let b = b.freeze();
        let mut r = Reader::new(&b);
        let out =
            parse_packet_entities(&mut r, Some(std::slice::from_ref(&from)), &Baselines::new())
                .unwrap();
        assert_eq!(out.len(), 1);
        assert!(!out[0].old_origin_explicit);
        assert_eq!(out[0].old_origin, out[0].origin);

        let frame = Frame {
            serverframe: 103,
            deltaframe: 101,
            ..Frame::default()
        };
        assert!(
            (frame.velocity_dt_for(&explicit) - 0.1).abs() < 1e-6,
            "server-stamped: 1 tick"
        );
        assert!(
            (frame.velocity_dt_for(&filled) - 0.2).abs() < 1e-6,
            "client-filled: the gap"
        );
        let uncompressed = Frame {
            serverframe: 103,
            deltaframe: -1,
            ..Frame::default()
        };
        assert!(
            (uncompressed.velocity_dt_for(&filled) - 0.1).abs() < 1e-6,
            "uncompressed: 1 tick"
        );
    }

    #[test]
    fn parses_uncompressed_frame() {
        let body = minimal_frame_body(10, -1);
        let mut r = Reader::new(&body);
        let ring = FrameRing::new();
        let f = parse_frame(&mut r, &ring, &Baselines::new()).unwrap();
        assert_eq!(f.serverframe, 10);
        assert!(f.valid); // deltaframe <= 0 → uncompressed
        assert!(f.entities.is_empty());
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn ring_store_and_delta_resolve() {
        let mut ring = FrameRing::new();
        // store a base frame at serverframe 5, then delta from it
        let base_body = minimal_frame_body(5, -1);
        let mut r = Reader::new(&base_body);
        let base = parse_frame(&mut r, &FrameRing::new(), &Baselines::new()).unwrap();
        ring.store(base);

        // a delta frame referencing deltaframe 5
        let body = minimal_frame_body(6, 5);
        let mut r = Reader::new(&body);
        let f = parse_frame(&mut r, &ring, &Baselines::new()).unwrap();
        assert_eq!(f.serverframe, 6);
        assert!(f.valid); // resolved delta from frame 5
    }

    #[test]
    fn stale_delta_is_invalid() {
        // deltaframe 99 was never stored → not valid, falls back to baseline.
        let body = minimal_frame_body(7, 99);
        let mut r = Reader::new(&body);
        let ring = FrameRing::new();
        let f = parse_frame(&mut r, &ring, &Baselines::new()).unwrap();
        assert!(!f.valid);
    }
}

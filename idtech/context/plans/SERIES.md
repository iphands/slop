<!-- hands-plan:v1 2026-12-19 -->
# idtech — Plan Series

Dependency chain and status of every plan. **Read this before creating a plan. Update it whenever
a plan is added, starts, completes, or is abandoned** — in the same commit as that change.

Plan status: `pending` | `in-progress` | `blocked` | `done` | `abandoned`.
Plans further out are intentionally light: an untouched pending plan is a **hypothesis, not a
contract** — re-read and revise it before starting (RULES.md Rule C).

**Next free plan number: `03`.** <!-- hp:next-free -->

> **North star (user directive, 2026-12-19):** Build playable games and mods on the vendored id Tech 4 / id Tech 4.5 engines (C++23, Linux) through reproducible patched builds that never modify `vendor/` — from the `plane-demo` and `idtech45-spike` proof points. No full game concept has been selected yet. <!-- hp:north-star -->
>
> **Ordering principle:** TBD — set when the second plan is written.

## Currently Active <!-- hp:active -->

<!-- One line per in-progress plan, in the order they should be worked:
     - **Plan NN** — <title>: in progress, X/Y tasks done; next TN (<short title>).
     When nothing is in progress: "None in progress — next up: Plan NN (`/hands-plan resume NN`)." -->

- **Plan 03** — Kess quality rework: pending (drafted 2026-12-19); next T1 (form spec and clay blockout).

## Plans <!-- hp:plans -->

Keep **Notes** to ~25 words — the detail lives in the plan's tracker.

| Plan | Title | Depends on | Status | Notes |
|------|-------|-----------|--------|-------|
| 01 | plane-demo AAA character | N/A | done | Kess (3,388 tris, 1024 atlas) textured in mirror; prototypes + export pipeline + hemisphere ambient landed 2026-12-19 |
| 02 | Kess stylized rework | Plan 1 | done | Subsurf-cage rebuild + painted AO atlas; single character only; closed 2026-12-19 |
| 03 | Kess quality rework | Plan 2 | pending | Segmented form + 2048 PBR bake + PDM1 v2; closeup quality bar |


<!-- Add these sections when they earn their place:

## Dependency Chain
```text
01_foundation
    ├── 02_feature_a
    │     └── 04_feature_c
    └── 03_feature_b
```

## Milestones
- After **01**: <an observable capability, phrased so it can be checked>.

## Execution Order
1. <which plans, in what order, and what may run in parallel>

## Backlog Rationale
- **NN — Title.** Why it exists and what it is blocked on, so whoever picks it up starts with context.
-->

## Abandoned / Superseded <!-- hp:abandoned -->

| Plan | Reason | Superseded by | Date |
|------|--------|---------------|------|

*(Record the reason. A plan dropped without one gets re-attempted six months later by someone who
doesn't know it failed.)*

## Standing Constraints <!-- hp:constraints -->

- `vendor/` is gitignored and populated by `./scripts/sync` (network + clean checkouts only); engine builds need a clean vendor checkout and leave artefacts under a temp root (`/tmp/opencode` by default).
- Runtime testing of engine builds needs original Doom 3 / BFG game data and a display/GPU — neither is in the repo; a successful build is not a runtime validation.
- GCC ASan/UBSan is unavailable on this machine (linker script references a missing versioned `libasan`); `clang-debug` covers sanitizers. libc++ headers are unavailable.
- `games/plane-demo/build/` is not covered by the top-level `/build/` ignore — add it to `.gitignore` (see init report).

---

Completed plans move to `completed/`, abandoned ones to `abandoned/` (RULES.md Rule C). When this
file passes ~30 KB, move the narrative of fully closed series to `completed/SERIES_ARCHIVE.md` and
leave one summary row per series here.

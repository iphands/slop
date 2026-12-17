<!-- hands-plan:v1 2026-12-16 -->
# context/ — glass's living memory

You are reading inside `context/`, the project's knowledge base. Agents that skip it repeat
solved problems; agents that don't write to it leave traps for the next one. **Read the relevant
files before new work. Write what you learn as you go — in the same commit as the work.**

`plans/RULES.md` is authoritative for how work is planned, verified and committed. Read it in
full before writing or executing a plan.

## Map <!-- hp:context-map -->

| Path | Holds | Read when |
|------|-------|-----------|
| `plans/RULES.md` | Plan/tracker format; the per-task rules (verification gate, commits, append-only git, lifecycle, harvest, evidence); project rules | Before any plan work — in full |
| `plans/SERIES.md` | Dependency chain, status, next free plan number, north star | Before creating or picking a plan |
| `plans/NN_example.md`, `plans/NN_example_tracker.md` | The skeletons to copy | Writing a plan |
| `plans/completed/`, `plans/abandoned/` | Closed plans (newest = current conventions) | Looking for precedent |
| `distilled.md` | Confirmed facts: formats, driver/runtime behaviour, measured limits (provenance-tagged) | Before new work |
| `pitfalls.md` | Bugs and gotchas, especially multi-attempt fixes | Before new work; after any fight with a bug |
| `v4l2.md` | V4L2 low-latency capture recipe, exposure vs fps, formats, our camera's modes | Touching capture |
| `ort.md` | ONNX Runtime / `ort`: EP plan, latency rules, models | Touching inference |
| `wgpu.md` | wgpu 31 / winit 0.30 / glam 0.34 API drift and Wayland behaviour (glass-window) | Touching the renderer or a window client |
| `patterns.md` | Design patterns (PiP at rect size, x-ray lines) with where used | Designing render/compose code |
| `../../context/` | slop-wide knowledge: `high_level.md` (dependency choices incl. glass's), `algo.md` (Kooima, One Euro, EPnP), `pitfalls.md` | Choosing a dependency or algorithm |

## Where Findings Go <!-- hp:context-routing -->

| You discovered… | Write it in | Shape |
|-----------------|-------------|-------|
| A confirmed fact (driver/runtime behaviour, format detail, measured limit) | `distilled.md` | Entry with provenance tag + evidence |
| A bug or gotcha, especially one that took more than one attempt | `pitfalls.md` | Problem / How to avoid / Sources |
| A dependency choice or rejected alternative | `../../context/high_level.md` | Short pros/cons, "used in: `glass`" |
| An algorithm worth reusing (filters, projection, solvers) | `../../context/algo.md` | Formula + short explanation |
| Library-specific API facts and signatures | `<lib_name>.md` here (`v4l2.md`, `ort.md`, …; create on first use) | Dense notes, tagged |
| A design pattern | `patterns.md` here (create on first use) | Short pattern + where used |
| Benchmark / latency numbers | The active plan's tracker Evidence table (raw files in `captures/`) | Rule P1 |
| Progress, a deviation from a plan, a negative result | The active plan's tracker | A row or a Notes/Deviations line |
| Anything that generalizes beyond this project | also `../../context/pitfalls.md` (or a `<lib>.md` / `high_level.md` there) | Same shape; keep project-specific detail here |

## Provenance <!-- hp:context-provenance -->

Tag every new fact with how it is known, and **never upgrade a tag without doing the work**:

- `[SOURCE]` upstream code (cite `path:line`), `[DOC]` documentation, `[REPO]` this repo's code/config, `[LIVE YYYY-MM-DD]` observed on a running system; unconfirmed items say `unconfirmed` and live under *Open Questions* / are tagged `[TODO]`
- Pitfalls that actually bit are tagged `[OBSERVED YYYY-MM-DD]`, to tell them apart from hazards
  seeded from reading.

## House Style <!-- hp:context-style -->

- **Dense.** No fluff — but never compress so far that a detail is lost.
- **No full source code** and nothing private or trademarked. Short algorithm explanations,
  formulas, signatures and architecture ideas are fine.
- Dates are ISO, from `date +%F`.
- A file past ~40 KB is split: `<name>/` with an `index.md` and one file per topic.
- A file that turns out wrong or stale is **fixed in place**, with a dated note of what changed.

## Honesty

**Never claim something is recorded unless the bytes are in the file.** Re-read the file after
writing it. "I noted that in pitfalls.md" is a factual claim about the tree.

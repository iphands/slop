<!-- hands-plan:v1 2026-12-19 -->
# context/ — idtech's living memory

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
| `distilled.md` | Confirmed facts, provenance-tagged | Before new work on engines, Vulkan, C++23, or tools |
| `pitfalls.md` | Bugs & gotchas, especially multi-attempt fixes | Before new work |
| `high_level.md` | Dependency / architecture choices: pros, cons, revisit-if | Choosing an engine, library, or sanitizer setup |
| `../../context/` | Parent (`slop`) living memory — general, not idtech-specific | Anything that generalizes beyond this project |

## Where Findings Go <!-- hp:context-routing -->

| You discovered… | Write it in | Shape |
|-----------------|-------------|-------|
| A confirmed fact (engine, Vulkan, C++23, or tool behavior; measured limit) | `distilled.md` | Provenance-tagged entry |
| A bug or gotcha, especially one that took more than one attempt | `pitfalls.md` | ~200-word Problem / How to avoid |
| A dependency or architecture choice (engine, Vulkan, SDL2, sanitizer) | `high_level.md` | Pros/cons table + revisit-if |
| A `<lib_name>.md` / `algo.md` / `patterns.md` fact | Create in `context/` on first use | Dense, provenance-tagged |
| Progress, a deviation from a plan, a negative result | The active plan's tracker | A row or a Notes/Deviations line |
| Anything that generalizes beyond this project | also `../../context/pitfalls.md` (or a `<lib>.md` / `high_level.md` there) | Same shape; keep project-specific detail here |

## Provenance <!-- hp:context-provenance -->

Tag every new fact with how it is known, and **never upgrade a tag without doing the work**:

- `[SOURCE]` (upstream code, cite `path:line`), `[DOC]` (documentation), `[REPO]` (this repo's own code/config), `[LIVE YYYY-MM-DD]` (observed on a running system)
- Pitfalls that actually bit are tagged `[OBSERVED YYYY-MM-DD]`, to tell them apart from hazards
  seeded from reading.

## House Style <!-- hp:context-style -->

- **Dense.** No fluff — but never compress so far that a detail is lost.
- **No full source code** and nothing private or trademarked. Short algorithm explanations,
  formulas, signatures and architecture ideas are fine.
- Dates are ISO, from `date +%F`.
- A file past ~40 KB is split: `<name>/` with an `index.md` and one file per topic.
- A file that turns out wrong or stale is **fixed in place**, with a dated note of what changed.
- `vendor/` holds third-party source clones: **read-only** reference; never write docs into it — distill into `context/`.

## Honesty

**Never claim something is recorded unless the bytes are in the file.** Re-read the file after
writing it. "I noted that in pitfalls.md" is a factual claim about the tree.

# Plans — Rules & Conventions

> Read this before writing any plan file or tracker file in `context/plans/`.

---

## Plan File Format

### Naming

- `NN_name.md` — two-digit zero-padded number, snake_case name (e.g. `65_modelview_skel_fix.md`)
- Sub-plans: `NN_N_name.md` (e.g. `15_1_worldmap_parser_terrain.md`)
- Trackers: `NN_name_tracker.md` — always paired with the plan
- `SERIES.md` — master dependency chain across all plans (no number)

### Metadata Block

Every plan file must open with a title and this metadata block:

```markdown
# Plan NN — [Title]

> **Status**: pending | in-progress | done
> **Created**: YYYY-MM-DD
> **Depends on**: Plan N | N/A
> **Goal**: One-sentence deliverable description.
> **Agent**: implementation agent (ralph-loop) | sub-agent | etc.

---
```

### Required Sections (in this order)

#### `## TL;DR`

```markdown
**What**: One sentence describing what is being done.

**Deliverables**:
1. Concrete output one
2. Concrete output two

**Estimated effort**: Small (2 h) | Small–Medium (half day) | Medium (1 day) | Large (3 days)
```

#### `## Context`

Background, rationale, prior findings, and decisions made. Use H3 subsections for complex plans:

- `### Pre-Identified Bug/Issue` — confirmed bugs documented before coding starts
- `### Why [Approach]` — justification for a design choice
- `### Key Facts` — research findings, format details

#### `## Step-by-Step Tasks`

One H3 per task, labeled `T1`, `T2`, etc.:

```markdown
### T1: [Task title]

**File**: `path/to/file.rs`

**What to do**: Detailed instructions.

**Before**:
```rust
// old code
```

**After**:
```rust
// corrected code
```
```

For large plans, group tasks into parallel waves with an explicit dependency matrix.

#### `## Critical Files`

| File | Change | Priority |
|------|--------|----------|
| `path/to/file.rs` | Description of change | P0 |

Priority values: `P0` = blocking, `P1` = important, `P2` = nice-to-have.

#### `## Open Questions / Risks`

Numbered list. Each point names the risk and suggests a mitigation.

#### `## Verification Checklist`

One checkbox per task, each a testable assertion:

```markdown
- [ ] T1: `cargo test` passes with ≥ 90% coverage on touched modules
- [ ] T2: `./bin/debug-image` confirms humanoid silhouette
```

---

## Tracker File Format

Every non-trivial plan gets a paired tracker: `NN_name_tracker.md`.

```markdown
# [Plan Title] — Tracker

## Overview
- Status: N% complete
- Start date: YYYY-MM-DD
- [Other plan-specific metrics]

## Resume Instructions
[How to pick up work if interrupted]

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: ... | `path/file.rs` | pending | |
```

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped`

---

## Per-Task Execution Rules

These rules apply to **every task** (T1, T2, …) during implementation. They are not optional.

### Rule A — Zero build errors and warnings

After completing each task:

1. Run `cargo build` — must exit 0 with **zero** errors and **zero** warnings.
2. Run `cargo clippy` — must exit 0 with **zero** warnings.
3. If any warnings remain, fix them before marking the task done.
4. **Never mark a task `done` while compiler warnings are outstanding.**

### Rule B — Commit at every task boundary OR MORE FREQUENTLY

**CRITICAL: YOU MUST COMMIT AT EVERY TASK COMPLETION. DO NOT WAIT.**

1. Make a commit **at the end of every task** — no exceptions! You can make smaller commits too. **DO NOT WAIT UNTIL A FULL PLAN IS COMPLETE TO COMMIT** (commit early and often).
2. Intermediate commits within a task are encouraged for logical checkpoints.
3. Commit message format: `task(TN): <short description>` where `TN` is the plan task number.
   - Example: `task(T1): fix bone mesh pre-translation placement`
   - Example: `task(T2): apply Y/Z coordinate flip to renderer`
4. The commit for a task must include only the changes for that task — do not batch multiple tasks into one commit unless they are inseparable.
5. **YOU MUST COMMIT BEFORE MARKING ANY TASK COMPLETE.** If you haven't committed, you haven't finished.

NOTE: YOU MUST make sure that linting, auto formating and (in rust) cargo clippy is run before every commit
NOTE: Fix all warnings before each commit
NOTE: All unit tests must pass before each commit!

**MANDATORY** bake commit reminders into the plan TODO / Task lists!

### Rule C — Move completed plans to `completed/` directory

**CRITICAL: WHEN A PLAN IS 100% COMPLETE, MOVE IT TO `completed/` IMMEDIATELY.**

1. When a plan and its tracker reach 100% completion (all tasks done, all verification passed):
   ```bash
   git mv context/plans/NN_name.md context/plans/completed/NN_name.md
   git mv context/plans/NN_name_tracker.md context/plans/completed/NN_name_tracker.md
   ```
2. Update `SERIES.md` to mark the plan **done** if not already marked.
3. **DO NOT LEAVE COMPLETED PLANS IN THE ACTIVE `context/plans/` DIRECTORY.**
4. If a plan is partially complete (some tasks done, some pending), **DO NOT MOVE IT**.
5. **Before starting a new plan, verify that the previous plan is either moved to `completed/` or marked as deferred/blocked in SERIES.md.**

**FAILURE TO MOVE COMPLETED PLANS IS A VIOLATION OF THESE RULES.**

---

## Content Style

- **Bold** for important terms; `code` for file names, variable names, commands.
- Dates always ISO format: `YYYY-MM-DD`.
- Absolute paths preferred in doc sections; relative paths acceptable inside task code blocks.
- Code blocks always carry a language specifier (` ```rust `, ` ```bash `, etc.).
- Cross-reference other plans as "Plan N" or "Plan N T2".
- **A plan never cites its own line numbers.** A plan's own edits move its own line numbers, so
  every intra-plan line citation is invalidated by the act of maintaining the plan — and no tier
  helps, because Tier 2's anchor cannot be verbatim *source* text when the target is prose. Cite the
  label instead: "T20's Verify line", "the T5 Revised block", "`decide_verdict`'s doc comment".
  Commit SHAs and dates are immutable and remain fine.
- **Never a bare `` `:NNN` `` continuation.** A citation is `path:line (anchor)`, `path` plus a
  symbol, or Tier 1b — it always names its file. A bare `` `:1171-1175` `` left to inherit a
  filename from the preceding clause is how four stale citations survived a sweep that looked
  clean: the sweep pattern `\.rs:[0-9]` cannot see them.
- **Name who checks, and how.** A citation rule with no detection method is a rule that fails
  silently. At the start of each task that touches cited files, run both:
  ```bash
  rg -n '[a-z_]+\.rs:[0-9]' context/plans/NN_name*.md      # qualified line numbers
  rg -n '(:[0-9]{2,}|\.rs:[0-9])' context/plans/NN_name*.md # + bare continuations
  ```
  The second is a superset of the first; run it alone if you only run one.
- **Qualify a path when two files share a basename.** `qbots/src/main.rs` and
  `brain/src/brains/main.rs` are both "main.rs". Plan 75 T3-b/T3-f cited bare `main.rs:378,416,437`
  and meant `brains/main.rs`; read against `qbots/src/main.rs` those lines are CLI arg declarations.
- **Citations carry an anchor, not just a line number.** A bare `file.rs:NNN` in an ACTIVE plan or
  tracker becomes a silent lie the moment anyone inserts a line above it. Plan 75 hit this twice in
  one day: a single helper insertion shifted a day's citations across three files, and a separate
  pass found the same disease in six more. Three tiers:
  1. **Symbol only, no number** — prefer this whenever a named item localizes it
     (`classify_session_end`, `retreat_pad()`, `Conn::reset_level_state`). The only tier that
     cannot rot, and the right default inside `.rs` comments.
     - **Tier 1b — container-qualified symbol**, for a *region* that has no single symbol to
       anchor ("the session loop", "the test mod", "the Evidence cell"). Name the enclosing
       item instead of a point: "`bot_supervisor_loop`'s session loop", "the `stats` test mod".
       These resolve uniquely, cannot rot, and imply the read window to an order of magnitude (a loop is O(100) lines, a
       test mod O(200)) — the one thing a symbol citation otherwise costs. Order of magnitude, not a count: a rule about rotting counts must not carry one.
     - **Duplicate symbols inside one file** are qualified by their arm or block, not by a
       number: "`had_session = true` in the `Ok(())` arm".
  2. **Anchored number** — when position matters (one site among several, or a line inside a long
     function): `` `main.rs:1149` (anchor "let n = res?") ``. The anchor **must be verbatim source
     text**, copied and not paraphrased — a paraphrase is unverifiable, rots silently, and is worse
     than no anchor at all.
  3. **Exempt** — inside `**Before**`/`**After**` snippets the quoted code *is* the anchor; do not
     annotate it.
  - **When an anchor and a line number disagree, the anchor wins** and the number is corrected in
    the same commit — or, where a task's code and its docs necessarily land separately, in the next
    docs commit of that same task. An anchor makes a stale citation *loud* only if someone checks it.
  - **Live vs historical — never renumber a historical citation.** A citation is **live** if it
    points at code that still exists and still means what the citation says: renumber or convert
    it. It is **historical** if it describes pre-fix state — a `Context`/Key-Fact paragraph, or a
    completed task's `**Before**` prose. For those, renumbering is not a fix, it is a *new* lie:
    the number would point at the **fixed** code while the sentence still claims to describe
    **the bug**. Two treatments instead — (i) convert to a **time-invariant symbol** that resolves
    in both states; "`had_session = true` in the `Ok(())` arm" reads correctly before *and* after
    the fix, and needs no number and no date. Or (ii) where the subject is gone entirely, **date
    it** ("as of `ca4bb7041`, pre-T5"). Never invent a current line for code that no longer exists.
  - **Prefer the citation form that fails detectably.** A symbol grep for `note_active` returns
    four hits and you see all four — ambiguity is *visible*. A stale line number returns one hit
    that looks plausible — ambiguity is *invisible*. A citation that resolves to the wrong place
    **silently** is worse than one that resolves to several places **loudly**. This is also why
    tier 1 outranks tier 2: it is not a trade-off, it is the safer default.
  - `completed/` plans and dated handoffs keep bare line numbers and are explicitly **not**
    maintained — AGENTS.md already draws this line for the retired 24/24 handoffs.
- **Insertion shifts citations — expect to renumber; do not constrain code layout.** A helper added
  above cited regions moves every citation below it. Plan 75 T5's `note_active` did exactly that,
  and it is the case that *motivated* this note rather than an exception to it: once the tier
  system above is in force, insertion churn is free, because tier 1/1b citations never move at all.
  So convert citations to symbols instead of placing a helper somewhere unnatural to protect a line
  number. Rust does not care about declaration order.

---

## Canonical Template

Use `context/plans/NN_example.md` as the template for every new plan. Copy it, rename it to
`NN_name.md` (with the next zero-padded plan number), and fill in all sections.

For historical context and real examples of the live format, browse `context/plans/completed/`.
Plans 60–67 are the most recent and reflect current conventions.

---

## Completed Plans

When a plan and its tracker reach 100% completion, move them to `context/plans/completed/`:

```bash
git mv context/plans/NN_name.md context/plans/completed/NN_name.md
git mv context/plans/NN_name_tracker.md context/plans/completed/NN_name_tracker.md
```

Update `SERIES.md` to mark the plan **done** if not already marked.
New plans may look into `context/plans/completed/` for historical context.

---

## Mandatory Header in Every New Plan

Every plan file must include this reminder block immediately after the metadata block:

```markdown
> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.
```

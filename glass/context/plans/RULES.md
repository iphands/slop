<!-- hands-plan:v1 2026-12-16 -->
# Plans — Rules & Conventions

> **Read this file in full before writing a plan, a tracker, or any code for a plan.**
> **This file wins** over a root `AGENTS.md`/`CLAUDE.md`, a plan, or a habit that disagrees.
> Sections marked `<!-- hp:… -->` come from the `hands-plan` skill. The plan-gate rows and the
> project gate belong to this project; in the other skill sections, project-specific text lives
> under a `#### Project addendum` heading — an addendum may tighten a rule, never loosen it.

---

## When Does a Change Need a Plan? <!-- hp:plan-gate -->

| Change | Plan? |
|---|---|
| A typo, a comment, a doc fix, a constant tweak, a one-file obvious fix | **No.** Do it, verify (Rule A), commit. |
| A change to the wire packet layout, flags or socket semantics (`glass-proto`, `include/glass.h`) | **Yes.** Every client (Rust, C, future emulator hooks) depends on it; a field changes meaning only with the user's say-so and a `version` bump (P3). |
| A new pipeline stage or model, or any change to the hot loop | **Yes.** The latency and zero-allocation targets (GOALS G2) are at stake; needs before/after measurement (P1). |
| Coordinate frame, pose solver, eye model or filter changes | **Yes.** Axis-sign and unit errors are invisible to the build; needs a live sign check (gate step 6). |
| A new client or integration (example scene, emulator hook, injected renderer) | **Yes.** Multi-file, spans render + protocol use. |

When in doubt, write the plan. It is cheap; an unplanned multi-file change is not.

---

## Files & Naming <!-- hp:naming -->

- `NN_name.md` — the plan. Number is **at least two digits** (`01`…`99`) and keeps growing past
  `99` (`100_…`). snake_case name. **Never renumber a file that exists.**
- `NN_N_name.md` — a sub-plan of plan `NN` (e.g. `03_1_storage_schema.md`).
- `NN_name_tracker.md` — the paired tracker. Every plan has one.
- `SERIES.md` — dependency chain, status of every plan, and the **next free plan number**.
- `NN_example.md` + `NN_example_tracker.md` — the canonical skeletons. Copy them; never edit
  them to write a plan.
- `<TOPIC>_RULES.md` — optional series-scoped rules (see *Series-Scoped Rules*).
- `completed/` and `abandoned/` — closed plans (Rule C). Created by the first close.

Take the next number from `SERIES.md` and confirm it is unused across the active directory,
`completed/` and `abandoned/`. If they disagree, use the larger and fix SERIES.

---

## Plan Format <!-- hp:plan-format -->

Copy `NN_example.md`. It must open with the title, this metadata block, and the mandatory
header — in this order:

```markdown
# Plan NN — [Title]

> **Status**: pending | in-progress | blocked | done | abandoned
> **Created**: YYYY-MM-DD
> **Revised**: YYYY-MM-DD — what changed (optional; add one every time the plan is re-scoped)
> **Depends on**: Plan N | N/A
> **Goal**: One-sentence deliverable.
> **Agent**: implementation agent | ralph-loop | sub-agent

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.
```

Required sections, in order. A required section is never deleted: if it genuinely does not apply,
write `N/A — <reason>` under its heading. Sections marked *optional* may be left out.

| Section | Must contain |
|---|---|
| `## TL;DR` | **What** (one sentence), numbered **Deliverables**, **Estimated effort**. |
| `## Scope` *(optional)* | What is in, what is out, and: if the work must cross the line, stop and record a blocker in the tracker instead of expanding scope. |
| `## Context` | Why the plan exists. `### Pre-Identified Bug/Issue` with the **command that reproduces it and its verbatim output** (for a feature: the command showing today's behavior) — never a paraphrase. `### Why [Approach]` naming the rejected alternative. `### Key Facts` as a table with a **How confirmed** column (command + date, `path:line`, or "unconfirmed — confirm in T1"). `### Rejected Claims` *(optional)*: things that look like bugs but are not — "do NOT re-fix", with the evidence. |
| `## Step-by-Step Tasks` | One `### TN: [title]` per task with **File**, **What to do**, **Before/After** (when the edit is known at planning time; otherwise name the target symbol and the evidence source), **Verify** (the command that exercises *this task's* change + expected output, then the project gate — mandatory), **Expected observation** (mandatory on measurement/investigation tasks: what would confirm, what would refute, what counts as noise — written *before* running anything), and **Commit** (the message, per Rule B). Large plans group tasks into **waves**, each with a stated exit gate. |
| `## Critical Files` | Table `File \| Change \| Priority` — `P0` blocking, `P1` important, `P2` nice-to-have. |
| `## Open Questions / Risks` | Numbered. Each names the risk or question and its *Mitigation* / *How we'll settle it*. **Never delete one.** Resolve it in place (~~strike~~ + "RESOLVED (T3): …") or mark it `deferred — <reason>` at the moment it is deferred. |
| `## Verification Checklist` | One checkbox per task, each a **testable assertion with an observable result** — not a restatement of the task. Closers: findings harvested (Rule D); plan + tracker moved and SERIES updated (Rule C). **Tick a box only against evidence you produced.** An untickable box stays unticked with a note saying why. |

---

## Tracker Format <!-- hp:tracker-format -->

Copy `NN_example_tracker.md`. Sections: **Overview** (percent complete as `N% (X/Y)`, start
date, where evidence lives), **Resume Instructions** (numbered — what to read, environment,
ordering constraints, commit format), **Open Unknowns** *(optional)*, **Progress**, **Evidence**
*(required when the plan produces numbers or live checks)*, **Notes / Deviations**,
**Follow-ups**.

- Task status values: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid`.
  `blocked`, `skipped` and `invalid` always carry a reason in the row's Notes cell.
- Record negative and inconclusive results ("tried X, no measurable effect, 3 runs"). They stop
  the next session from repeating the work.
- **Notes / Deviations** is where a plan premise that turned out wrong is written down. Be blunt.
- A row never records its own commit hash — the row lands in the same commit (Rule B). The
  commit format makes the commit findable instead.
- When the first task starts: plan `Status` → `in-progress`, the SERIES row → `in-progress` and
  listed under *Currently Active*, tracker `Start date` set — all in that task's commit.

---

## Per-Task Execution Rules

These apply to **every task** (T1, T2, …). They are not optional.

### Rule A — The verification gate <!-- hp:gate -->

A task is verified when you have **observed the change working**, not when it compiles and not
when the diff looks right. Reading the diff is not verification.

1. Run the project gate below after every task. It must exit 0 with zero errors and zero warnings.
   Fix warnings before marking anything done.
2. Know what the gate cannot see. Exercise the behavior the task changed — run it, hit it,
   render it, measure it — and record what you observed in the tracker.
3. Prove the thing you tested is the thing you built — that the new build actually loaded.
   A binary, image or driver that never ran "passes" every test.
4. Anything a human sees (UI, output, logs) must be **looked at**, not inferred from a passing
   build.
5. **Keep the gate current.** A task that adds behavior the gate should exercise (a flag, a mode,
   an endpoint) updates the project gate in the same commit.
6. **Never mark a task `done` on unverified work.**

#### Project gate <!-- hp:gate-project -->

There is no workspace yet: Plan 01 creates it. Until a step's target exists (no `clients/c/`,
no `glassd`), that step is `N/A — <reason>` in the tracker, never silently skipped.

**Every commit**, in order, from `glass/`:
1. **Format:** `cargo fmt --all --check` → exit 0.
2. **Lint, warnings are errors:** `cargo clippy --workspace --all-targets -- -D warnings` → exit 0.
   (`cargo build` alone exits 0 with warnings — never use it as the pass condition.)
3. **Tests:** `cargo test --workspace` → exit 0, `0 failed` in every `test result:` line.
4. **C ABI** (once `clients/c/` exists):
   `cc -std=c11 -Wall -Wextra -Werror -Iinclude clients/c/*.c -o target/glass_c_example` → exit 0.
   The header's `_Static_assert`s on size/offsets are what this step really checks.

**When the area is touched:**
5. **Protocol / IPC** (`glass-proto`, `glassd`, `glass-client`, `glass-cat`, `include/`, `clients/c/`):
   ```bash
   cargo build -q --release -p glassd -p glass-cat      # its own statement — see pitfalls.md
   target/release/glassd --fake & GP=$!; sleep 0.5
   target/release/glass-cat --count 120 --check --stats --quiet   # → "check: ok", exit 0, ~120 Hz
   timeout 10 target/glass_c_example 60 | tail -1                  # → "ok: 60 packets, 0 seq gaps, 0 decode errors"
   kill $GP; wait $GP                                              # stop only the daemon you started
   ```
   `glassd`'s first log line / `glassd --version` must show the current SHA (see *Build actually loaded*).
6. **Capture / tracking** (`glass-capture`, `glass-track`, the hot loop). **No human needed**: it
   runs on the recorded clips (Plan 08; `captures/rec_2026-12-17_{still_90s,moves_60s}.glassrec`,
   sha256s in Plan 08's tracker Evidence). **Ask the user before the latency runs**
   (they are a benchmark), and check `tuned-adm active` = `balanced` (the reference; the user
   switches it, never the session).
   - **Latency:** `glassd --replay <still clip> --replay-fps 29.29` (the live camera rate) +
     `glass-cat --stats --count 1000`, ≥ 3 runs (Rule P1) → p50/p99 capture→publish, rate, seq gaps
     and the stage windows from glassd's log in the tracker Evidence. glassd's log must show
     `hot path clock floor set uclamp_min=1024 effective=1024` (the default; Plan 05 T2). Without
     it, the landmark stage runs at the idle clock and the numbers are not comparable. On the M2
     it must also show `threads pinned, one P-core each main=4 workers=[5, 6, 7]` (the default;
     Plan 05 T12); without it, whole 5 s windows can run the landmark model ~2.2× slower.
   - **Axis signs:** `glassd --replay <moves clip> --replay-fps 120` + `glass-cat --count 3700 >
     out.txt` (one full ping-pong cycle), then
     `python3 -I tools/replay_signs.py out.txt <moves clip>.cues 1800` → `signs: ok`, exit 0
     (each of left/right/up/down/near/far moves the README *Coordinate frames* axis the promised
     way by ≥ 20 mm).
   - **Live camera** only when `glass-capture` or the camera path changes: `glassd` on the real
     camera + `glass-cat --check --count 300` (no face needed) → `check: ok`, ~29 Hz, 0 gaps.
     Replay cannot see sensor/driver timing; re-record the clips if the camera setup changes.
     With `--idle-close-s 3` also: no `/dev/video*` in `/proc/<pid>/fd` at start and again ~3 s after
     the client left (log: `camera closed: no client`), and a second `glass-cat` gets packets (Plan 15).
7. **Look at it** (`examples/window`, any HUD or human-read output): run it and look — a human or a
   screenshot confirms the parallax / output. A passing build says nothing about what is on screen.
   For `examples/window`, with `glassd --fake` running, capture and LOOK at every layout:
   `for v in real world pip pip-swapped; do target/release/glass-window --windowed --view $v --capture captures/window_<date>_$v.ppm --exit-after 1.5; done`
   (world view: laptop shows the live room, yellow frustum meets the screen corners, dummy at the
   tracked head, no cyan cone by default; PiP: bordered inset top-right, 25 % wide; `H: keys` on a
   dark panel lower-left). Once more with `--view world --webcam-cone`: cyan webcam cone from the
   top bezel. Once with `--view real --show-keys`: the key list lower-left, crisp, not mirrored.
   Every layout also shows the stats line top-left (`…fps … | cam …fps cap>pub … | glass real`
   with glassd running; take the captures with `--capture-at 2 --exit-after 2.5` so it has data),
   left of the PiP inset, never over it.

**Build actually loaded:** `glassd` logs its version + git SHA at start-up; it must equal
`git rev-parse --short HEAD` (with `-dirty` if uncommitted) before steps 5–6 count.

**Blind spots:** steps 1–4 cannot see wrong axis signs, wrong units, latency regressions, camera
mode/exposure behaviour, socket back-pressure or rendering errors. Steps 5–7 exist for exactly
those; a task touching those areas is not `done` on steps 1–4 alone.

**Prerequisites:** Rust stable with clippy + rustfmt, a C compiler (`cc`), a V4L2 camera for step 6,
a Vulkan-capable GPU for step 7. Models via `tools/fetch_models.sh` (once it exists) for step 6.
CUDA/TensorRT features can only be verified on the x86 + NVIDIA box (see SERIES constraints).

**Baseline at init (2026-12-16):** steps 1–3 fail — `error: could not find Cargo.toml in
/home/iphands/prog/slop/glass or any parent directory` (no workspace yet). Steps 4–7: no target yet.
Plan 01 T1 makes steps 1–3 pass.

### Rule B — Commit at every task boundary (or more often) <!-- hp:commit -->

**YOU MUST COMMIT BEFORE MARKING ANY TASK COMPLETE.** If you haven't committed, you haven't
finished.

1. Commit at the end of **every** task. Smaller intermediate commits are welcome. **Never wait
   for the plan to finish.**
2. One task per commit — do not batch tasks unless they are truly inseparable.
3. Message format: `[glass][P<n>][T<n>][<topic>] <imperative summary>` — sub-project scope, plan
   number (not zero-padded), task number, short area tag (`proto`, `capture`, `track`, `ipc`,
   `window`, …). Outside a plan: `[glass] <topic>: <summary>`. Plan bookkeeping replaces the task
   tag: `[glass][P<n>][plan] add <title>`, `[glass][P<n>][revise] …`, `[glass][P<n>][close] <title>:
   <outcome>`.
   - `[glass][P1][T2][proto] add Packet v1 with static offset asserts`
   - `[glass][P3][T4][track] skip detector while ROI tracking holds`
4. **Tracker row in the same commit.** The row update — and any `context/` update the task
   produced — lands with the work. Stage explicit paths: `git add <paths>`, never `git add -A`.
5. The full project gate (Rule A) passes before every commit.
6. A change in observable behavior updates `README.md` (and `GOALS.md` when a target changes) in the same commit.
7. **Never push** — the human pushes after review. **No co-author trailers** unless asked.
8. Every task in a plan carries its `**Commit**:` line, so the reminder is baked in.

### Rule B2 — Git history is append-only <!-- hp:append-only -->

**Never rewrite a commit — not even the one you just made.** Banned unless the human explicitly
asks, in that moment:

| Banned | Why |
|---|---|
| `git commit --amend` | replaces a commit that may already be public |
| `git rebase` (any form) | rewrites every commit it touches |
| `git reset --hard`, any reset that drops a commit | discards history |
| `git push --force` / `--force-with-lease` | forces the rewrite onto everyone else |
| `git revert` | corrections are hand-written, not machine-generated |
| `git stash`, `git checkout -- <path>`, `git restore`, `git clean` on work you did not make | destroys someone else's uncommitted work |

1. A mistake in a commit — wrong content, wrong message, a claim that turned out false — is
   fixed by a **new commit** that says what was wrong and corrects it.
2. This holds **even when the commit looks unpushed.** Push state changes without you seeing it.
3. **Chain edit-then-commit with `&&`** so a failed edit can never be followed by a commit that
   claims it worked: `edit_files.sh && git commit -m "…"`.
4. **A commit message is a factual claim about the tree.** If it says a file was updated,
   re-read that file before writing the message.

> **Why this rule exists** (the incident behind it, in the project this skill came from,
> 2026-07-18): a scripted edit hit an assertion and wrote nothing, but the unchained `git commit`
> on the next line ran anyway — a commit whose message claimed updates it did not contain. It had
> already been pushed; "fixing" it with `--amend` diverged `main` from `origin/main` and forced a
> force-push. A follow-up commit would have cost nothing.

> Full rule: [`../../../CLAUDE.md`](../../../CLAUDE.md) § Git discipline.

### Rule C — Plan lifecycle: `completed/` and `abandoned/` <!-- hp:lifecycle -->

1. When a plan and its tracker reach 100% (every row `done`, `skipped` or `invalid` with a
   reason; checklist ticked against evidence), move them **immediately**, in the same commit as
   the SERIES update, and fix links that pointed at the old path:
   ```bash
   mkdir -p context/plans/completed
   git mv context/plans/NN_name.md context/plans/completed/NN_name.md
   git mv context/plans/NN_name_tracker.md context/plans/completed/NN_name_tracker.md
   ```
2. **A partially complete plan does not move.**
3. A plan dropped before completion moves to `abandoned/` **with its reason recorded in
   SERIES.md**. A plan dropped without a stated reason gets re-attempted six months later by
   someone who doesn't know it failed.
4. Before starting a plan, every other `in-progress` plan must be listed in SERIES under
   *Currently Active*, or marked `blocked`/`deferred` there with a reason.
5. **A pending plan is a hypothesis, not a contract.** Before starting one, re-read it against
   what has landed since it was written; if anything it relies on changed, update it and add a
   `Revised` line.

### Rule D — Harvest the knowledge before you close the plan <!-- hp:harvest -->

A plan is not done when the code works. It is done when what you learned is on disk.

1. Record findings **as you go**, in the same commit as the task that found them. Where each
   kind of finding goes is defined in `context/AGENTS.md`.
2. Anything that took more than one attempt to understand or fix (not a formatter re-run)
   becomes a pitfall entry.
3. At close, check that every finding the tracker mentions actually landed.
4. **Never claim a finding is recorded unless the bytes are in the file.**

### Rule E — Evidence over assertion <!-- hp:evidence -->

1. **Reality is the oracle** — the running system, the upstream source, the measured output. A
   test that asserts our own values proves nothing about correctness.
2. **A plan premise is a claim.** When reality contradicts the plan: record the measurement, do
   what reality does, and mark the plan item `invalid` as written — in the tracker and in the
   commit body. Do not bend the code to the plan.
3. **Below the bar is a row, not a silence.** Anything left unfinished, unverified or
   disagreeing gets a Follow-ups row in the tracker, naming this plan or a later one.
4. "Inconclusive" is a valid, recordable outcome. Never round it up to a win.
5. Cite the source of a fact as `path:line` or the exact command that showed it.

---

## Project Rules <!-- hp:project-rules -->

Project-specific rules, numbered **P1, P2, …**. They may tighten the core rules above, never
loosen them. This section belongs to the project; `hands-plan resync` never rewrites it.

### P1 — Every number carries provenance and variance

This project's numbers are its product. An unsourced number is worse than no number, because it
gets cited.

1. **N ≥ 3 runs.** Report mean and spread. One run is an anecdote.
2. **A delta inside the spread is "within noise"** — write those words. Never report it as a win,
   a regression, or a trend.
3. **Name the source**: input/capture, build (git SHA or version string), environment and
   settings. It goes in the tracker's Evidence table.
4. **Change one thing at a time.** A different build *and* different settings in one comparison
   measures nothing.
5. **Check the environment first** (throttling, background load, warm vs cold caches). A run under
   a bad state is re-measured, not caveated.
6. **Inconclusive is a valid, recordable outcome.** Record it. Do not round it up.

### P2 — Capture hygiene

1. Captures, traces and raw result files go in `captures/` (or the project's equivalent) and are
   **gitignored** — they are large and regenerable.
2. Name them so they are identifiable six months later: `<workload>_<YYYY-MM-DD>_<what-varies>.<ext>`.
3. The tracker's Evidence table says which capture backs which number.
4. **Restore the system after a session** — sysctls, env vars, swapped drivers/binaries, debug
   flags. The next session's baseline depends on a known state.

### P3 — Tracking improvements go into `glassd`, not into a client

User contract, 2026-12-18: every client must inherit an upgrade without changing.

1. **Anything that changes where the eye or head is** (filters, corrections, gains, calibration)
   is computed in `glassd` / `glass-track`. Clients render, recentre, and send settings.
2. **The default stream is the corrected one**: the simplest correct facts, for a client that asks
   for nothing.
3. **Whatever a correction changes must stay visible in the raw block**, which a client can ask for
   and which no setting affects.
4. A client-side correction is a bug, even as a first step: an improvement tried in
   `glass-window` alone reaches nobody else (Plan 13 did this; Plan 14 moved it).

---

## Series-Scoped Rules <!-- hp:series-rules -->

When several plans share a decision rule (how to reuse code across components, a format both
sides must agree on, an extraction strategy), write it **once** as `context/plans/<TOPIC>_RULES.md`
naming the plan range it governs, link it from each of those plans' headers and from SERIES, and
retire it when the series closes.

Red flag in any plan: **"copy from X" / "port from X" without saying whether the code is
extracted to a shared home, kept where it is, or used only as a reference.** Fix the plan first.

---

## Content Style <!-- hp:style -->

- **Bold** for important terms; `code` for file names, identifiers and commands.
- Dates are ISO `YYYY-MM-DD`, taken from `date +%F` — never guessed.
- Code blocks always carry a language (` ```rust `, ` ```bash `).
- Cross-reference plans as "Plan N" or "Plan N T2"; cite sources as `path/file:line`.
- Dense, no fluff — but never so compressed a detail is lost.

---

## Templates & History <!-- hp:templates -->

- New plan: copy `NN_example.md` → `NN_name.md` and `NN_example_tracker.md` →
  `NN_name_tracker.md` (drop their first-line `hands-plan` stamp), take the number from SERIES,
  fill every section, add the SERIES row, and bump **Next free plan number**.
- For real examples of the live format, browse `context/plans/completed/` — newest first.

# idtech

Experiments with games built on the id Tech 4 and id Tech 4.5 engines (C++23, Linux):
reproducible patched-engine builds that never modify `vendor/`, a from-scratch Vulkan FPS
demo (`games/plane-demo/`), and a C++23 safety probe. No full game concept has been
selected yet. See `README.md` for layout, sync, and build status.

## Build & verify

`context/plans/RULES.md` (Rule A, *Project gate*) is the full pre-commit gate. In short:

```bash
for preset in gcc-debug gcc-release clang-debug clang-tsan; do
  cmake --preset "$preset" && cmake --build --preset "$preset" && ctest --preset "$preset" || exit 1
done
cmake -S games/plane-demo -B games/plane-demo/build -G Ninja -DCMAKE_BUILD_TYPE=Debug
cmake --build games/plane-demo/build
./games/plane-demo/build/plane-demo --self-test
./scripts/tests/build-engine.test.sh
```

Engine builds (only when touching `games/idtech45-spike/`, patches, or
`scripts/build-engine.sh`): `./games/idtech45-spike/build.sh` — then confirm
`git -C vendor/idtech45 status --short` is empty. Runtime testing needs the original
game data and a display/GPU; a successful build is not a runtime validation.

<!-- hands-plan:begin v1 -->
## Plans & Context

`context/` is this project's living memory and `context/plans/` its plan system.
**`context/plans/RULES.md` is authoritative** — where this file and RULES.md disagree, RULES.md wins.

This is a sub-project of `slop`: `../CLAUDE.md` (git discipline, shared conventions) also applies.

- **Before non-trivial work:** read `context/plans/RULES.md` in full (its first table says what
  needs a plan), then `context/plans/SERIES.md` (active plans, next free number, north star).
  New plan = copy `NN_example.md` + `NN_example_tracker.md`, register it in SERIES.
- **Working a plan:** follow the tracker's Resume Instructions → pass the project gate
  (Rule A) → commit `[idtech][P<n>][T<n>][<topic>] <summary>` with the tracker row in the same commit. One
  task per commit.
- **Git:** never push; no co-author trailers; history is append-only — fix a bad commit with a
  new one, and chain `edit && git commit`.
- **Knowledge:** read `context/AGENTS.md` for what lives where; record findings as you go, and
  harvest them before a plan moves to `completed/`.
- **Current state lives in `SERIES.md`**, not in this file.
- **Honesty:** never claim something is done, verified or recorded unless it is — on disk, in the
  command output.
<!-- hands-plan:end -->

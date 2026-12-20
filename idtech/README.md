# id Tech experiments

Experiments with games built on the id Tech 4 and id Tech 4.5 engines.

## Repository layout

```text
idtech/
├── .gitignore                 # ignores /vendor/ and /build/
├── CMakeLists.txt             # standalone C++23 safety probe
├── CMakePresets.json
├── .clang-tidy
├── scripts/
│   ├── sync                   # source checkout synchronization
│   ├── build-and-run.sh       # build plane-demo (cache reused) + self-test + launch
│   ├── build-engine.sh        # patched CMake build from a temporary vendor copy
│   └── tests/
│       └── build-engine.test.sh
├── vendor/                    # ignored; populated by scripts/sync
│   ├── idtech4/               # id-Software/DOOM-3
│   └── idtech45/              # RobertBeckebans/RBDOOM-3-BFG
├── tools/
│   └── cpp23_probe.cpp
└── games/                     # game-specific C++ code and content
```

The CMake project is a standalone C++23 safety probe. It does not build either vendored engine.

## Sync source checkouts

From this directory:

```bash
./scripts/sync
```

The script can also be invoked by path from another working directory. It clones missing repositories, fast-forwards clean checkouts, initializes submodules, and prints the resulting commits. It refuses dirty, diverged, detached, or unexpectedly configured checkouts instead of discarding local work.

Current upstream mappings are:

| Local directory | Upstream |
| --- | --- |
| `vendor/idtech4` | `https://github.com/id-Software/DOOM-3.git` |
| `vendor/idtech45` | `https://github.com/RobertBeckebans/RBDOOM-3-BFG.git` |

Both upstreams currently use the `master` branch. The initial sync policy is to fetch the latest revision; a tracked commit lock can be added later for reproducible builds.

## Patched engine builds

`scripts/build-engine.sh` builds a vendored CMake engine without modifying
`vendor/`. It requires a clean Git vendor checkout, copies it to a temporary
directory, applies `--patch` files in order (each checked with
`git apply --check` first), then configures and builds out-of-tree. The
temporary source and build directories are printed and kept for inspection.

```bash
./scripts/build-engine.sh \
  --name my-game \
  --source vendor/idtech45 \
  --cmake-source neo \
  --patch games/my-game/patches/001-feature.patch \
  --cmake-arg -DFFMPEG=ON \
  --cmake-arg -DBINKDEC=OFF
```

Use `--check-patches` to validate a patch stack without invoking CMake, and
`--dry-run` to print the planned CMake commands. `IDTECH_BUILD_TMP` (or
`--temp-root`) selects the temporary parent directory; `JOBS` and `--jobs`
select parallelism. Games keep their own thin wrapper that supplies the
engine, patch stack, and CMake definitions, as `games/idtech45-spike/build.sh`
does.

The helper is covered by fixture tests that stub CMake:

```bash
./scripts/tests/build-engine.test.sh
```

## C++23 safety probe

The probe exercises `std::expected`, `std::optional`, `std::variant`, `std::span`, `std::mdspan`, `std::string_view`, `std::format`, `std::print`, concepts, `consteval`, and `std::jthread`. It is a compile/run smoke test, not a proof of memory safety.

Requirements are CMake 3.28 or newer, Ninja, and a C++23 compiler and standard library. The checked-in presets are:

| Preset | Purpose |
| --- | --- |
| `gcc-debug` | GCC debug build with hardening |
| `gcc-release` | GCC optimized build with hardening and fortification |
| `clang-debug` | Clang debug build with ASan/UBSan and `clang-tidy` |
| `clang-tsan` | Clang debug build with TSan |

Run all four with:

```bash
for preset in gcc-debug gcc-release clang-debug clang-tsan; do
  cmake --preset "$preset"
  cmake --build --preset "$preset"
  ctest --preset "$preset"
done
```

The CMake options are:

- `IDTECH_SAFETY_HARDENING` — enable the selected compiler and standard-library hardening (default `ON`).
- `IDTECH_SAFETY_ASAN_UBSAN` — enable a separate ASan/UBSan build (default `OFF`).
- `IDTECH_SAFETY_TSAN` — enable a separate TSan build (default `OFF`).
- `IDTECH_SAFETY_CLANG_TIDY` — run `clang-tidy` during the build (default `OFF`).
- `IDTECH_SAFETY_LIBCPP` — use libc++ with Clang (default `OFF`; requires a libc++ installation).

ASan/UBSan and TSan are mutually exclusive and must be enabled in separate build directories. For example, a manual TSan configuration is:

```bash
cmake -S . -B build/clang-tsan -G Ninja \
  -DCMAKE_CXX_COMPILER=clang++ \
  -DCMAKE_BUILD_TYPE=Debug \
  -DIDTECH_SAFETY_TSAN=ON
cmake --build build/clang-tsan
ctest --test-dir build/clang-tsan --output-on-failure
```

Sanitizer runtimes and some hardening flags depend on the installed toolchain. A configuration that cannot link its sanitizer runtime should be treated as unavailable on that machine, not as a passing safety check.

## C++ safety conventions

New game and shared code should use C++23 features deliberately:

- Use `std::expected<T, E>` for recoverable errors and `std::optional<T>` for absent values.
- Use `std::variant` with `std::visit` for tagged states and `[[nodiscard]]` for results that must be consumed.
- Prefer RAII ownership with `std::unique_ptr` and `std::shared_ptr`; avoid manual `new`/`delete` in new code where practical.
- Use `std::jthread` and `std::stop_token` for cooperative thread shutdown.
- Use concepts and `constexpr`/`consteval` for template constraints and compile-time invariants.
- Use spans and string views only with explicit lifetime and bounds contracts. They are non-owning views, not automatic bounds or lifetime checks.
- Use a lock-held `Synchronized<T>`-style API for shared mutable state rather than exposing data and a mutex independently.

C++23 does not provide a borrow checker. Compiler hardening, sanitizers, and `clang-tidy` reduce risk but do not provide Rust-equivalent guarantees. Apply strict checks to new code first; old engine ABI boundaries may need explicit wrappers and documented exceptions.

## Validation status

On the current machine, `gcc-debug`, `gcc-release`, `clang-debug` (ASan/UBSan and `clang-tidy`), and `clang-tsan` all build and pass the probe test. GCC ASan/UBSan remains unavailable because its installed linker script references a missing versioned `libasan` runtime; libc++ headers are also unavailable. The maintained `idtech45` fork now builds successfully with FFmpeg enabled in `/tmp/opencode/rbdoom-build-ffmpeg`, using Clang, DXC, ISPC, SDL2, OpenAL, Vulkan, ncurses, and FFmpeg development libraries. The build produced `RBDoom3BFG` and `rbdmap`; runtime testing still requires the original game data.

## Upstream build status

The vendored checkouts are source trees; build readiness is documented below:

- `vendor/idtech4` documents an old SCons build in `neo/` for GNU/Linux. SCons is not installed in the current environment, and the release uses old toolchain assumptions.
- `vendor/idtech45` is the maintained `RobertBeckebans/RBDOOM-3-BFG` fork, with CMake Linux build files and recursive submodules. Its Linux build has been validated out-of-tree with `FFMPEG=ON` and `BINKDEC=OFF`; the required dependencies are now installed.
- Neither source tree includes the original game data. Both are GPL-licensed with additional terms or exceptions; consult each checkout's license and README files before distributing derivatives.

## Build and run plane-demo

```bash
./scripts/build-and-run.sh            # incremental build, --self-test, launch
./scripts/build-and-run.sh --headless # one lavapipe screenshot instead of a window
./scripts/build-and-run.sh --all      # full project gate first (4 presets + engine tests)
```

The CMake cache in `games/plane-demo/build` is reused; a stale
`CMAKE_MAKE_PROGRAM` in it is repointed in place. Use `--clean` to wipe.

## Game development

Each game should live under `games/<game-name>/` with its own C++ game/mod code, content, documentation, and build target. Choose the appropriate vendored engine and use its existing game/mod interface where practical. Keep engine patches tracked outside `vendor/`; use separate patch sets or checkouts if games need divergent engine changes.

The id Tech 4.5 startup integration spike is implemented in `games/idtech45-spike/`. Its wrapper delegates to `scripts/build-engine.sh`, which applies the tracked patch only to a temporary source copy; the resulting engine executable builds successfully while the vendor checkout remains clean. A full game concept, content, and runtime validation are still needed.

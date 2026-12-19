# id Tech 4.5 integration spike

This is a technical C++ game/mod integration smoke test, not a game concept.

The target is the maintained `RobertBeckebans/RBDOOM-3-BFG` checkout in `vendor/idtech45`. The patch in `patches/001-startup-smoke.patch` adds one startup log message to `idGameLocal::Init`, proving that game-specific C++ changes can be applied and compiled through the engine's existing game initialization path.

`build.sh` is a thin wrapper around `scripts/build-engine.sh`: it copies the vendor checkout to a temporary directory, applies the patch there, and builds with FFmpeg enabled. The vendor checkout is never modified. Build artifacts and the patched source are left under `/tmp/opencode` for inspection.

```bash
./games/idtech45-spike/build.sh
```

Set `JOBS` to control parallelism or `IDTECH_SPIKE_TMP` to change the temporary parent directory. A local validation build completed successfully, and the spike message was verified in the resulting executable. Runtime testing still requires the original Doom 3 BFG game data and a display/graphics environment.

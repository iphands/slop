# Games

Game-specific C++ code and content belong in subdirectories of this directory.

No full game concept has been selected yet. The current engine target is `idtech45` (`RobertBeckebans/RBDOOM-3-BFG`), and the startup integration spike in `idtech45-spike/` has been built successfully with FFmpeg enabled.

`halo-plane-demo/` is a separate from-scratch, Linux-only Vulkan FPS demo (plane, Spartan-style character, plasma rifle, drone waves, and a reflective mirror wall) that does not use either vendored engine. It is validated headlessly with `--self-test` and an offscreen `--headless --screenshot` render.

A new game should include:

- `src/` for its C++ game/mod implementation.
- `content/` for game-specific assets and configuration.
- `README.md` documenting the selected engine (`idtech4` or `idtech45`), build target, and content/licensing requirements.

Use the engine's existing game/mod interface where practical. Keep engine patches tracked outside `vendor/`; use separate patch sets or checkouts if games need divergent engine changes. Build patched engines through `scripts/build-engine.sh` with a thin game-specific wrapper, so patch validation and vendor cleanliness stay consistent.

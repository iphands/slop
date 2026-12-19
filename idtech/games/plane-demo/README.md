# plane-demo

A from-scratch, Linux-only, Vulkan FPS demo. No engine, no assets — one
C++23 source file and eight GLSL shaders.

## What it is

- **The plane**: a 20×20 m hangar floor with procedural panel grid and
  hazard stripes, boundary walls, interior walls, and crates.
- **The Player**: first-person character with WASD movement, mouse look,
  sprint, jump, head bob, and a plasma rifle viewmodel with recoil and
  muzzle flash. The rifle uses an energy pool that overheats and vents.
- **The fight**: alien drones fly in waves, strafe, and fire plasma bolts.
  Shield regenerates after damage; health needs pickups. Shield, health,
  and energy cells respawn around the arena.
- **The mirror**: the north wall carries a chrome-framed mirror. The scene
  is re-rendered from a camera reflected across the mirror plane (with the
  gun flipped too), clipped to the mirror's front side, and sampled by the
  mirror quad — so you see the room behind you and your own weapon. The
  player body seen in the mirror is a Blender-modelled character
  (`assets/kess.pdm`, exported by `tools/blender/export_character.py`),
  textured from a single 1024×1024 atlas; the headless screenshot should
  show that textured character facing the player, not boxes.
- **The HUD**: shield, health, and plasma energy bars, wave/score, hit
  marker, damage vignette, and a 3×5 bitmap font rendered from a generated
  texture.

## Build

Requires a Vulkan SDK (headers, `glslc`, libvulkan) and SDL2, on Linux.

```bash
cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Debug
cmake --build build -j 2
./build/plane-demo
```

Controls: WASD move, mouse look, left click fire, Shift sprint, Space jump,
R restart, Esc quit.

## Headless validation

Logic checks need no GPU:

```bash
./build/plane-demo --self-test
```

A full offscreen render (software Vulkan / lavapipe) writes a PPM of the
player facing the mirror:

```bash
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json \
  ./build/plane-demo --headless --screenshot /tmp/plane-mirror.ppm
```

## Layout

- `src/main.cpp` — game logic, geometry, HUD, and the Vulkan renderer.
- `shaders/` — world, viewmodel, mirror, and HUD shaders (compiled to
  embedded SPIR-V by CMake).
- `CMakeLists.txt` — Linux/Vulkan/SDL2 only; no cross-platform shims.

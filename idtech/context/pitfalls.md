# Pitfalls & Gotchas — idtech

Every bug, gotcha and trap — **especially anything that took more than one attempt to fix.** Read
before new work. Tag entries that actually bit `[OBSERVED YYYY-MM-DD]`; untagged entries are
hazards seeded from reading, not incidents.

# Blender: unused images are purged on save; `bpy_prop_array` has no `.x`

## Problem

[OBSERVED 2026-12-19] `bpy.data.images.new("kess_atlas", 1024, 1024)` created in a build
script disappeared after `bpy.ops.wm.save_mainfile` — the export then failed with
`image 'kess_atlas' not found; images: ['Render Result', 'Viewer Node']`. Blender drops
datablocks with zero users on save. Separately, `Image.size` and UV `.uv` are
`bpy_prop_array` in Blender 5.3.1, so `img.size.x` / `uv.x` raise
`AttributeError: 'bpy_prop_array' object has no attribute 'x'` (exit 0 from
`blender --background` unless the script calls `sys.exit(1)` itself).

## How to avoid

Wire every image you must keep into a material node (ShaderNodeTexImage) before
saving, or set a user. Index prop arrays (`size[0]`, `uv[0]`, `uv[1]`). Wrap
export scripts so any exception calls `sys.exit(1)` with a message listing what
was wanted vs what was found.

## Sources
- idtech: `tools/blender/export_character.py`, `build_kess.py` (T6)

Cross-cutting entries also go up to `../../context/pitfalls.md`; project-specific ones stay here.

<!-- Entry template (~200 words per half; quote the symptom verbatim):

# <Pitfall title>

## Problem
[OBSERVED YYYY-MM-DD] What happened, the exact error/output, why it was confusing, what was
tried first and why that failed.

## How to avoid
The fix, the rule that prevents it, and how to detect it early next time.

## Sources
- <project/sub-project>: `<short_filename>` (`<function_name>`)
-->

---

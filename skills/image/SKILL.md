---
name: hands-image
description: Generate game art with the local Qwen-Image-2.1 server (stable-diffusion.cpp sd-server at $HANDS_IMAGE_URL, default http://cosmo.lan:8710) — concept art, sketches and model sheets, character anchors, sprite sheets, animation frames (run, walk, idle, attacks in eight directions, drawn over rendered pose guides and scored against them), seamless tiles, icon sets, UI art, backgrounds, and edits of existing images. Use when the user asks to make, draw, generate, animate or fix game assets, sprites, sprite sheets, animations, concept art, textures, tiles, icons or placeholder art. Verbs — probe, style, concept, sketch, character, sprites, animate, tiles, icons, ui, scene, edit.
argument-hint: "<probe|style|concept|sketch|character|sprites|animate|tiles|icons|ui|scene|edit> [what to make]"
allowed-tools: Bash(${CLAUDE_SKILL_DIR}/bin/hi-gen:*), Bash(${CLAUDE_SKILL_DIR}/bin/hi-post:*), Bash(${CLAUDE_SKILL_DIR}/bin/hi-pose:*), Bash(${CLAUDE_SKILL_DIR}/bin/hi-anim:*), Bash(${CLAUDE_SKILL_DIR}/bin/hi-selftest:*), Bash(ls:*), Bash(file:*), Bash(date:*)
---

# hands-image

**Arguments:** `$ARGUMENTS`

**SKILL_DIR = `${CLAUDE_SKILL_DIR}`** — wherever another file of this skill says `$SKILL_DIR/…`,
it means this literal path. Only this file is substituted.

Four tools do the work. Run them by full path:

- `$SKILL_DIR/bin/hi-gen` — talks to the image server (`probe`, `gen`, `batch`, `regen`, `cancel`, `sizes`).
- `$SKILL_DIR/bin/hi-post` — turns generations into assets (`info`, `alpha`, `trim`, `slice`,
  `normalize`, `pack`, `pixelize`, `palette`, `contact`, `onion`, `anim`, `tile`, `mask`, `score`, `check`).
- `$SKILL_DIR/bin/hi-pose` — renders pose guides with ground truth for animation (`list`, `render`, `sheet`).
- `$SKILL_DIR/bin/hi-anim` — runs an animation spec end to end: guides, generation, scoring, selection, packing.

All print `--help`. None needs anything beyond Python 3 and Pillow (hi-gen: Python 3 only).

## Route

1. The **first word is the verb**; the rest says what to make. Invoked without a typed command
   (you decided the task needs art): pick the verb from the table.
2. **Read `$SKILL_DIR/verbs/<verb>.md` in full and follow it.** Read a guide or reference file
   only when the verb file points at it.
3. No arguments, or an unknown verb → print this table and stop. Do not guess.

| Verb | Makes | Needs first |
|---|---|---|
| `probe` | nothing — reports what the server can do right now | — |
| `style` | `STYLE.md`, the project's art rules that every prompt reuses | probe |
| `concept` | concept art: environments, characters, props, key art | style |
| `sketch` | line art, silhouettes, thumbnails, turnaround / model sheets | style (optional) |
| `character` | one approved **anchor** image of a character + `CHARACTER.md` | style |
| `sprites` | static sprite sheets and one-off poses: sliced, aligned, packed + atlas JSON | character |
| `animate` | **anything that moves**: run, walk, idle, attacks, in up to eight directions — drawn over pose guides and scored against them | character |
| `tiles` | seamless textures and tile sets | style |
| `icons` | sets of item / ability icons with transparent backgrounds | style |
| `ui` | panels, buttons, frames, logos and lettering | style |
| `scene` | backgrounds and parallax layers | style |
| `edit` | changes to an existing image: restyle, repaint a region, upscale a pick | the image |

## The loop (every verb)

1. **Probe.** `hi-gen probe` at the start of each session, before the first generation. The
   loaded model changes what works and how long things take (`verbs/probe.md`).
2. **Read the project's `STYLE.md`** (and `CHARACTER.md` when a character is involved). If there
   is none, run the `style` verb first — except for a one-off the user described completely.
3. **Draft cheap.** Several seeds or prompt variants at the 1k tier.
4. **Look.** Build a contact sheet (`hi-post contact`) and open it with the Read tool. Judge it
   against `$SKILL_DIR/guides/qa.md`. Numbers from `hi-post check` support the look; they do not
   replace it.
5. **Fix or regenerate.** Change the prompt for a wrong idea, the seed for a bad draw, a mask
   for one bad region. Generation is seconds, so regenerate rather than argue with a result.
6. **Finalise** with `hi-post`, then **report**: the files, the seeds, what you rejected and
   why, and anything that is still wrong.

## Hard rules

- **Never call an asset good without having opened it.** A generation that succeeded is not a
  picture that is right. If you could not view it, say so.
- **Never start, stop, restart or reconfigure the image server**, and never download model
  files. If the server is down, wrong, or lacks a capability, report exactly what `probe` said
  and stop that part of the work.
- **Never overwrite an asset.** Both tools refuse by default; `--force` is for your own
  `work/` files only, never for `raw/` or `final/` files the user has seen.
- **Keep `raw/` and its sidecar `.json` files.** They are the only way to reproduce an image.
- **Never commit or push** generated files. Say what was written and let the user decide.
- **Say what was not verified.** `reference/calibration.md` lists what has been measured on this
  server; anything outside it is an expectation, and you label it as one.
- Do not imitate a named living artist, and do not reproduce a specific existing game's
  characters or art. Describe the look in its own terms.

## Where files go

Use the asset directory the project already has. If it has none, default to:

```text
assets/gen/STYLE.md
assets/gen/<kind>/<slug>/raw/     untouched generations + sidecars + manifest.jsonl
assets/gen/<kind>/<slug>/work/    cleaned, sliced, normalised frames, review sheets
assets/gen/<kind>/<slug>/final/   what the game loads: PNG, atlas JSON, preview
```

`<kind>` is the verb (`concept`, `sprites`, …); `<slug>` is a short name for the thing.

## Reference (load on demand)

| File | When |
|---|---|
| `$SKILL_DIR/guides/prompting.md` | before writing any prompt for this model |
| `$SKILL_DIR/guides/consistency.md` | whenever the same character or style must recur |
| `$SKILL_DIR/guides/qa.md` | every time you review a result |
| `$SKILL_DIR/guides/animation.md` | before `animate`: key poses, frame counts, motion files |
| `$SKILL_DIR/reference/research.md` | why animation is done with pose guides; what else exists |
| `$SKILL_DIR/reference/model.md` | sizes, presets, settings |
| `$SKILL_DIR/reference/calibration.md` | what is measured on this server, and what is not |
| `$SKILL_DIR/reference/api.md` | only when hi-gen is not enough |

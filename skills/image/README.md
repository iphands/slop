# hands-image

A Claude Code skill that makes game art with a self-hosted **Qwen-Image-2.1** server
(stable-diffusion.cpp `sd-server`): concept art, sketches and model sheets, characters, real
sprite sheets with an atlas, seamless tiles, icon sets, UI art, backgrounds, and edits.

It is four tools plus the instructions for using them well:

- `bin/hi-gen` — talks to the server. Python 3 standard library only.
- `bin/hi-post` — cleans, slices, aligns, packs, pixelises, scores and reviews. Python 3 + Pillow.
- `bin/hi-pose` — renders pose guides (a keyframed mannequin in eight directions) with the
  ground truth needed to score results against them.
- `bin/hi-anim` — runs an animation spec end to end: guides, generation, scoring, automatic
  selection, packing.

## Install

```bash
ln -s /home/iphands/prog/slop/skills/image ~/.claude/skills/hands-image
```

Then `/hands-image <verb> <what to make>`. Claude may also load the skill by itself when a task
clearly calls for generated game art; to make it typed-only like hands-plan, add
`disable-model-invocation: true` to the frontmatter of `SKILL.md`.

While the skill runs, `hi-gen`, `hi-post` and `hi-selftest` are pre-approved; other writes ask.

## The server it expects

| | |
|---|---|
| Software | stable-diffusion.cpp `sd-server` with the native `/sdcpp/v1` API (falls back to `/v1/images/*`) |
| Address | `$HANDS_IMAGE_URL`, default `http://cosmo.lan:8710` |
| Weights | Qwen-Image-2.1 (base or Turbo GGUF), Qwen3-VL-8B text encoder, `qwen_image_2.1_vae_bf16.safetensors` |
| For reference-image editing | the Qwen3-VL **vision projector**, passed as `--llm_vision` |

The skill never starts, stops or configures the server and never downloads models.
`bin/hi-gen probe --deep` says in a few seconds what the running server can do.

**As measured on 2026-12-13 the server had no vision projector**, so reference editing (`--ref`)
failed with "Qwen Image 2.1 editing requires Qwen3-VL vision weights". Everything else worked.
The skill's sprite method does not depend on it, but the documented "anchor + reference" method
stays untested until the projector is loaded.

## Verbs

| Command | Makes |
|---|---|
| `/hands-image probe` | a report of the server's model, limits and abilities |
| `/hands-image style` | `STYLE.md` — the frozen style clause every prompt reuses |
| `/hands-image concept <what>` | explored and finalised concept art |
| `/hands-image sketch <what>` | pencil/ink studies, thumbnails, turnaround sheets |
| `/hands-image character <who>` | an approved anchor image + `CHARACTER.md` |
| `/hands-image sprites <who, which poses>` | static sheet PNG + atlas JSON |
| `/hands-image animate <who, which motions>` | scored animation sheet (run, walk, idle, attacks; up to 8 directions) + atlas with stride and no-slide speed |
| `/hands-image tiles <material / set>` | seamless textures (tested and repaired) and tile sets |
| `/hands-image icons <list>` | a matching icon set, sliced and named |
| `/hands-image ui <element>` | frames, buttons, logos |
| `/hands-image scene <place>` | backgrounds, parallax layers |
| `/hands-image edit <image, change>` | enlarge, restyle, repaint a region |

## How animation is made (the short version)

Pose is never described in words. `hi-pose` draws every frame's pose as a mannequin in the
character's colours; the model repaints those guides as the character, next to an approved
standing figure, in two gentle image-to-image passes; `hi-post score` measures each result
against its guide (silhouette, legs, motion, per-part colour); `hi-anim` keeps the best of
several candidates per frame and reports what still fails. See `verbs/animate.md` and, for why,
`reference/research.md`.

```bash
hi-anim guides ANIMATION.json     # look at the guides first
hi-anim run ANIMATION.json        # generate, score, select, assemble, pack
```

## How a static sprite sheet is made (the short version)

1. The whole sheet is **one generation** — rows are animations, every frame described in its own
   sentence. Measured: figures in one image are one character; a second image is not, even with
   the same seed.
2. `hi-post alpha` cleans the native transparency; `slice --expect N` cuts the figures by
   content and fails loudly if the count is wrong.
3. `normalize` gives one scale, one cell, feet on one baseline; `check`, `contact --guides` and
   `onion` are for review.
4. A bad frame is repaired by inpainting it inside the sheet (`hi-post mask` + `hi-gen --init
   --mask`), which keeps the character.
5. `pack` writes the sheet and two atlas files; `anim` writes a preview.

```bash
hi-gen  gen --prompt-file work/sheet_prompt.txt --alpha --size 2048x1536 --n 4 --out raw --name sheet
hi-post alpha raw -o work/clean
hi-post slice work/clean/sheet_1234.png --out work/slices --expect 12
hi-post normalize work/slices --out work/frames --height 160 --margin 4
hi-post check work/frames && hi-post contact work/frames -o work/frames.png --guides --cols 4
hi-post pack work/frames -o final/hero.png --cols 4 --tag idle:0-3:4 --tag walk:4-7:8 --tag attack:8-11:10:once
```

## What is and is not verified

`reference/calibration.md` is the record: setup, timings, the numbered findings, and a list of what
was **not** measured (reference editing, base-weights settings, larger sheets, LoRA, importing
the atlas into an engine, most of `ui` and the parallax procedures). Verb files mark untested
steps as such. When something new is measured, add a dated row there.

## Licence note

The model card names the "Qwen Research License Agreement". Nobody read it while building this
skill. Check it before shipping generated assets in anything commercial.

## Layout

```text
SKILL.md                  router, the generate → look → fix loop, hard rules
verbs/<verb>.md           one procedure per verb
guides/prompting.md       prompt structure and the rules that came from measurement
guides/consistency.md     the three ways to keep a character the same
guides/qa.md              review checklists per asset kind
guides/animation.md       key poses, frame counts, writing a motion file
reference/api.md          the sd-server contract hi-gen speaks
reference/model.md        sizes, presets, settings ([doc] / [measured] / [choice])
reference/calibration.md  what was measured on this server
reference/research.md     how others do sprite animation, and what was taken from it
templates/                STYLE.md, CHARACTER.md, jobs.example.json
motions/                  run, walk, idle, slash: joint-angle curves
bin/hi-gen  bin/hi-post  bin/hi-pose  bin/hi-anim  bin/hi-selftest
```

## Maintaining

- `bin/hi-selftest` must print `OK` (offline: fake server, synthetic images, file checks).
- A new verb: add `verbs/<verb>.md`, a row in the `SKILL.md` table, and the name in
  `argument-hint` — the selftest compares all three.
- Bump `VERSION` and add a `CHANGELOG.md` entry.
- After a server or model change: `bin/hi-gen probe --deep`, then re-measure what the change
  could affect and append to `reference/calibration.md`.

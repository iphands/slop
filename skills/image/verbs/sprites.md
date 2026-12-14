# sprites — a sprite sheet of one character in several poses

> **For anything that moves — run, walk, idle, attacks, eight directions — use
> `verbs/animate.md` instead.** Poses described in words come out as near-copies with legs that
> do not alternate (F3, F23). This file is for static sheets: a set of distinct poses, portraits,
> a turnaround, where exact motion does not matter.

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.
Read `$SKILL_DIR/guides/prompting.md` and `$SKILL_DIR/guides/consistency.md` first.
Findings (Fn) are in `$SKILL_DIR/reference/calibration.md`.

Result, in `assets/gen/sprites/<slug>/final/`: `<slug>.png` (uniform cells), `<slug>.json`
(generic atlas), `<slug>.aseprite.json`, `<slug>.gif` (preview).

**The fact everything rests on:** figures drawn in one image are one character (F1); a second
image is a different character even with the same words and seed (F2). So a sheet is generated
**whole**, and repaired **in place**.

## 0. Preconditions

- `hi-gen probe --deep` done this session.
- `STYLE.md` exists; the character has a `CHARACTER.md` (description block). If the character's
  master sheet already exists (`verbs/character.md`, method A), **start at step 3** with it.
- Know from the game: camera, frame size on screen, which animations, frames per animation.

## 1. Plan the sheet

One row per animation, 4 frames per row. Tested layouts:

| Frames | `--size` | Time (Turbo) | Per figure |
|---|---|---|---|
| 4 (1 row) | 2048x512 | ≈5 s | ≈400 px tall |
| 12 (3 rows of 4) | 2048x1536 | ≈20 s | ≈400 px tall |

Other layouts (6 per row, 4 rows, 2k sizes) are untested: allowed, but verify the count and look.
More animations than one sheet holds → make the master sheet with the most important three,
then add the rest by inpainting into a larger canvas (`guides/consistency.md`; untested) — or,
if `reference editing = yes`, by `--ref` (untested here).

## 2. Write the prompt — one sentence per frame

Skeleton (measured; fill the brackets, keep the rest):

```text
A sprite sheet of one game character, <description block>, <view> facing right, drawn
<N> times in <R> rows of <C>. Row 1, <animation>: <pose 1>, <pose 2>, <pose 3>, <pose 4>.
Row 2, <animation>: <pose 1>, <pose 2>, <pose 3>, <pose 4>. … Identical character, identical
size and colors in all <N> frames, full body. Wide empty gaps between all figures, nothing
touching. No ground, no floor line, no shadows, no text, no numbers. <STYLE clause>
```

Save it as `work/sheet_prompt.txt` — inpainting reuses it.

Pose sentences. Describe **extremes**, limbs by name, left to right. Those marked ✓ produced
correct frames here; the rest follow the same pattern and are untested.

| Animation | Frames |
|---|---|
| idle | standing still · shoulders slightly raised · standing still · shoulders slightly lowered, mouth closed |
| walk ✓ | right leg stretched far forward, left leg far back, arms swinging · legs together under the body, standing tall · left leg stretched far forward, right leg far back, arms swinging the other way · legs together, body slightly lowered |
| run | leaning forward, right knee high, left leg pushing off behind · both feet off the ground, body stretched · leaning forward, left knee high, right leg pushing off · both feet off the ground, body tucked |
| jump | crouching low, arms back · pushing off, arms swinging up · at the top, knees tucked · falling, legs reaching down |
| attack ✓ | weapon raised overhead · weapon swinging down in front · weapon low in front, body leaning in · recovering upright |
| hurt | head snapped back, arms flung out · bent over, one hand on the chest |
| death | staggering backward · falling to the knees · collapsing sideways · lying flat on the ground |
| cast | arms drawn in, hands glowing · one arm thrust forward, palm open · arm extended, leaning in · returning to stance |

Notes from the measured runs:

- **Do not write "breathing".** It draws breath puffs on the idle frames, and "no breath clouds"
  did not remove them (F16). The idle row above avoids the word; it removed the puff from the
  one frame it was tried on (by inpainting), so check the others.
- **Name carried items in every row.** A staff appeared only in the row that mentioned it (F17).
  Write "holding the staff" in the idle and walk rows too, or the character drops it.
- The one run strip tried (described as leaps, in a separate image) came out in a three-quarter
  front view although the prompt said side view — check the view of every row.
- From a side view you cannot tell from stills whether walk frames 1 and 3 show opposite legs.
  Say so in the report and let the user watch the GIF.

## 3. Generate candidates, clean, pick

```bash
D=assets/gen/sprites/dwarf
hi-gen gen --prompt-file $D/work/sheet_prompt.txt --alpha --size 2048x1536 --n 4 --out $D/raw --name sheet
hi-post alpha $D/raw -o $D/work/clean
hi-post contact $D/work/clean -o $D/work/candidates.png --thumb 1000 --cols 1
```

Open `candidates.png`. Reject a sheet for: wrong figure count, figures touching, a ground line,
a wrong character, repeated poses. Pick one. Its seed goes in `CHARACTER.md`.

## 4. Slice — and believe the count

```bash
hi-post slice $D/work/clean/sheet_<seed>.png --out $D/work/slices --expect 12
```

- Exit 0: N figures, written row-major as `frame_00.png …`, boxes in `slices.json`.
- Exit 3: **the frames are not usable.** The message lists how many figures each merge gap
  found. Touching figures cannot be separated by content — choose another candidate or
  regenerate. `--grid 4x3` cuts evenly instead, but only when the model spaced the figures
  evenly; look before trusting it.
- Detached bits (a thrown axe, a spark) merge into the nearest figure within the gap; tiny
  specks are dropped and counted in the message.

## 5. Normalise

```bash
hi-post normalize $D/work/slices --out $D/work/frames --height 160 --margin 4
```

One scale for all frames (a crouch stays short), feet on one baseline, centred by centre of
mass, one cell size. `--height` is the tallest frame's content height in pixels: choose it from
the size the game draws the character at (2× that is a good master size).

- `--scale each` forces equal heights. It is wrong for anything but a set of equal standing
  poses, and it hides scale errors. Do not use it to make a `check` flag go away.
- `--anchor center` for things without feet (projectiles, pickups, effects).

## 6. Check and look

```bash
hi-post check   $D/work/frames --anchor $D/work/frames/frame_01.png
hi-post contact $D/work/frames -o $D/work/frames.png --guides --cols 4 --thumb 220
hi-post onion   $D/work/frames/frame_0[4-7].png -o $D/work/onion_walk.png --scale 2
```

Open `frames.png` and each row's onion. Go through "Sprite frames" in `$SKILL_DIR/guides/qa.md`.
`check` flags height changes above 12% (expected for attack and crouch — explain each one),
feet off the baseline, clipped cells, leftover background, colour drift from the anchor.

## 7. Repair single frames in place

A wrong frame is redrawn inside the sheet, so it stays the same character (F11):

```bash
hi-post mask $D/raw/sheet_<seed>.png -o $D/work/mask5.png --slices $D/work/slices/slices.json --index 5 --grow 24
hi-gen gen --init $D/raw/sheet_<seed>.png --mask $D/work/mask5.png --alpha --size 2048x1536 \
           --prompt-file $D/work/sheet_prompt.txt --n 3 --out $D/raw --name sheet_fix5
```

Use the **raw** sheet and the **original** prompt (edit only that frame's sentence if the pose
itself was the problem). Then clean, slice with `--expect`, and take **only frame 5** from the
repaired sheet into `work/slices/` — replacing that one file is your own work file, so `--force`
is fine there. Re-run steps 5–6.

If more than a third of the frames need repair, the sheet was a bad draw: go back to step 3.

## 8. Pixel art (only if `STYLE.md` says so)

```bash
hi-post pixelize $D/work/frames --out $D/work/px --height 64 --colors 16 --outline "#1a1a1a"
hi-post contact  $D/work/px -o $D/work/px.png --pixel --cols 4 --thumb 256
```

- A detailed painted source turns to mush at small sizes (F12: at 48 px the face was lost).
  Generate the sheet in a pixel-friendly style (few flat colours, big shapes, thick outline) or
  use a larger cell. Decide by looking at `px.png`.
- `--palette assets/gen/STYLE.hex` snaps to the project palette instead of extracting one.
- All frames share one palette (`work/px/palette.hex`).
- Pack from `work/px` instead of `work/frames` in the next step.

## 9. Pack

```bash
hi-post pack $D/work/frames -o $D/final/dwarf.png --cols 4 \
        --tag idle:0-3:4 --tag walk:4-7:8 --tag attack:8-11:10:once
hi-post anim $D/work/frames/frame_0[4-7].png -o $D/final/dwarf_walk.gif --fps 8
```

`--tag NAME:FROM-TO:FPS[:once]` names an animation; `:once` marks it non-looping.
`dwarf.json` holds cell size, frame rectangles, pivot (bottom centre) and the animations;
`dwarf.aseprite.json` is the same data in Aseprite's sheet layout. Neither has been imported
into a game engine by this skill — say so, and offer to adapt the format to the project's loader.
For engines that filter textures, add `--padding 2`.

## 10. Report

Sheet, atlas, preview paths · seed, size, model · cell size and frame count · every `check` flag
with your explanation · frames repaired by inpainting · what you could not judge (motion: you
saw stills, not the animation — ask the user to watch the GIF).

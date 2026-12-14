# animate — animation frames from pose guides, scored against them

`hi-pose`, `hi-anim`, `hi-gen`, `hi-post` below mean `$SKILL_DIR/bin/hi-pose` and so on.
Read `$SKILL_DIR/guides/animation.md` first. Findings (Fn) are in
`$SKILL_DIR/reference/calibration.md`; why the method is what it is, in
`$SKILL_DIR/reference/research.md`.

Use this verb for anything that moves: run, walk, idle, attacks, in one or eight directions.
(`sprites` is for static sheets and one-off poses.) Result, in `<out>/final/`: `<name>.png`,
`<name>.json` (atlas with stride and a no-foot-slide speed per animation), `<name>.aseprite.json`.

**The idea:** the pose is never described in words. `hi-pose` draws each frame's pose as a
mannequin in the character's colours and proportions; the model repaints those guides as the
character (masked image-to-image, F24); and because the harness drew the guide it can measure
every result against it. Nothing is accepted on looks alone.

## 0. Preconditions

- `hi-gen probe` this session (the calibrated strengths below are for the Turbo weights).
- An approved **standing figure per generated direction** — from `verbs/character.md`. With no
  reference editing on the server, make them as one turnaround sheet from the concept (F19).
  Usual set: `s`, `se`, `e`, `ne`, `n`; `w`, `sw`, `nw` are mirrored.
- `CHARACTER.md` with the description block; `STYLE.md` with the style clause and camera pitch.

## 1. Write the spec

Copy `$SKILL_DIR/templates/ANIMATION.json` next to the character and fill it in.

| Key | Set it to |
|---|---|
| `description`, `style` | the frozen texts, verbatim |
| `items` | one sentence naming what is held in which hand, in every frame (F17) |
| `anchors` | the standing figure for each direction you generate |
| `mirror` | directions produced by flipping (`"w": "e"`); the atlas records the handedness swap |
| `body.heads`, `body.bulk` | the character's proportions: head-heights tall (3 chibi … 7 adult), limb thickness. **Measure them on the anchor** — a guide with a bigger head or cape gives a bigger head or cape (F28) |
| `body.palette` | part → colour, sampled from the anchor (`hi-post palette`), so the guide is "dressed" like the character |
| `camera.pitch` | 0 for side-on figures; 20–40 for a top-down game. Must match how the anchors were drawn |
| `motions` | from `hi-pose list`: `run`, `walk` (8 frames), `idle` (4), `slash` (6, one-shot). `figure` per motion when a raised weapon would leave the cell (`hi-pose` warns) |
| `passes` | `[0.6, 0.7]` — two gentle passes beat any single strength (F25). On Turbo, strength moves in steps of about 0.125 (F26); above ~0.85 the guide is ignored (F27) |
| `candidates` | 3 or more seeds per direction; the selector needs alternatives |
| `accept` | minimum scores per frame; see step 4 |

## 2. Look at the guides before spending generations

```bash
hi-anim guides ANIMATION.json        # writes work/<motion>/<dir>/canvas.png for every direction
hi-pose sheet <out>/work/run/guides -o <out>/work/run/guides.png
```

Open them. Check: proportions like the anchor beside them; the right limbs in front for each
direction; nothing leaving its cell; the motion reads as the motion. A wrong guide makes eight
wrong frames — fix `body` or the motion file now.

## 3. Run

```bash
hi-anim run ANIMATION.json                 # everything, then assemble and pack
hi-anim run ANIMATION.json --only run:e    # one motion:direction while tuning (no packing)
```

About 45 s per candidate per direction on Turbo (two passes at 2560×1024). Finished generations
are reused, so re-running after a change to `accept` or the scorer costs seconds.

For every direction it prints each candidate's mean scores, then which sheet it took, which
frames it replaced from another candidate, and which frames **failed**. Exit code 1 means some
frames are below `accept`: that is a result to report, not to hide.

## 4. What the scores mean

`hi-post score` compares each frame with its guide (`<out>/work/<motion>/<dir>/cand_<seed>/scorecard.json`):

| Score | Meaning | Seen on a good run (Turbo, F24) |
|---|---|---|
| `pose_iou` | overlap of the whole silhouette with the guide | 0.60–0.78 |
| `lower_iou` | the same below the hip line: **the legs** | 0.45–0.74 |
| `motion_ratio` | change to the next frame ÷ the guide's change; ≈1 is right, ≈0 is a copied frame | 0.8–1.3 |
| `facing` | skin colour in the head area, compared with the guide: catches a figure drawn **from behind when it should face the viewer** (or the reverse), which a silhouette cannot. Needs `body.palette.face` to be the character's skin colour | front view: guide 0.18, right result 0.16, wrong results 0.00–0.05 |
| `inconsistency` | colour make-up against the sheet's typical frame: a prop appearing, vanishing or flipping | ≤0.08 on a steady sheet; 0.17 on frames where the shield flipped |
| `color_distance` | overall colours vs the anchor | 0.15–0.25 |

A silhouette cannot tell a front view from a back view, nor which of two identical legs is the
near one. `facing` covers the first (comparing chest and cape colours did **not**: a short cape
leaves the back as tunic-coloured as the front). The second does not change the picture for a
symmetric character.

## 5. Review — the numbers narrow it down, you still look

```bash
# guide outline over every chosen candidate frame
#   <out>/work/<motion>/<dir>/cand_<seed>/overlay.png
hi-post contact <out>/work/frames -o <out>/work/frames.png --guides --cols 8 --thumb 200
hi-post onion   <out>/work/frames/00*_run_e_*.png -o <out>/work/onion_run_e.png --scale 2
```

Open the overlay of each chosen sheet and the final contact sheet. Go through "Animation" in
`$SKILL_DIR/guides/qa.md`: facing, legs alternating, items present in every frame, the same face
and outfit across frames, nothing clipped.

Fixes, cheapest first:

| Seen | Do |
|---|---|
| a direction drawn facing the wrong way in every candidate | more `candidates`; then stronger view words in `view_words.<dir>` |
| legs loose (low `lower_iou`) | lower the second pass (`[0.6, 0.6]`), or match `body` to the anchor better |
| looks like the mannequin | raise the second pass one step (`[0.6, 0.75]`) |
| an item flickers (sword gone, shield flipped) | name it in `items`; add it to the palette; accept that small props are the weakest part (see limits) |
| one frame wrong | it is replaced automatically when another candidate passes; otherwise add candidates |

## 6. Use it in the game

The atlas gives, per animation: frame list, fps, loop, `stride_px`, `speed_px_per_s` (move the
character at this speed and the feet do not slide), `mirrored_from`. Frames keep the guide's
vertical motion: flight frames sit above `baseline_y`, so do not re-centre frames in the engine.

## Limits to state in the report

- Measured on one character, Turbo weights, mostly the side view. Front and back views work but
  need the facing check; treat new characters as unproven until scored.
- Small props (sword angle, which face of the shield shows) follow the guide loosely and can
  change between frames.
- Motion was judged from stills, overlays and scores. Ask the user to watch it.
- Reference editing (`--llm_vision`) would let each frame take the approved figure as a
  reference as well as the guide. Not available on this server, not measured.

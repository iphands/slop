# scene — backgrounds and parallax layers

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.
Read `$SKILL_DIR/guides/prompting.md` first. Findings (Fn) are in `$SKILL_DIR/reference/calibration.md`.

Measured here: wide painted environments at 1536×864 (≈6 s) and 2752×1536 (≈28 s), and keeping
a pick's composition when enlarging (F6). Parallax layering and horizontal looping below are
**untested** procedures built from measured parts.

## A. A single background

Explore and finalise exactly as in `verbs/concept.md` (several different prompts × seeds at 1k,
pick, then `--init pick --strength 0.35 --tier 2k`). Differences for an in-game background:

- Say the camera of the game: "for a side-scrolling game, straight side view, level horizon".
- Keep the play area calm: "the lower third is a plain, uncluttered walkable band" — sprites
  must read against it.
- No characters, no focal object in the middle unless asked.
- Lower contrast and saturation than the sprites: "muted, low-contrast, slightly hazy".

## B. Parallax layers [untested]

Each layer is a separate transparent image; they will not match as exactly as figures inside
one image do (F2), so carry the match in words: same palette words, same light direction, same
style clause, and decreasing contrast with distance.

| Layer | `--alpha` | Prompt core |
|---|---|---|
| sky | no | "a flat sky backdrop, <time of day>, soft gradient, a few distant clouds, no ground" |
| far | yes | "distant <mountains/skyline> silhouettes in a horizontal band across the lower half, pale and hazy, nothing in the upper half" |
| mid | yes | "<hills/buildings/trees> in a horizontal band across the lower half, medium contrast" |
| near | yes | "foreground <foliage/rocks/pillars> framing the bottom and sides, dark and detailed, the center empty" |

```bash
hi-gen batch work/layers.json            # one item per layer, shared STYLE clause and seed
hi-post alpha raw -o work/clean
```

Review them **stacked**: composite the cleaned layers in order onto the sky and look at that
image, not at the layers one by one. Reject a layer whose light direction or palette disagrees.

## C. Looping horizontally [untested]

A scrolling layer must wrap left-to-right. Same idea as tile repair, one axis only:

```bash
hi-post tile layer.png --axis x --offset work/off.png --seam-mask work/band.png --band 192
hi-gen  gen --init work/off.png --mask work/band.png --size <layer size> --prompt "<the layer's prompt>" --out raw --name layer_loop
hi-post tile raw/layer_loop_<seed>.png --preview work/loop.png --n 2
```

Add `--alpha` for transparent layers (and use the raw layer as the input to the offset). Open
`loop.png` and look at the vertical join in the middle.

## Sizes

2752×1536 is the largest table size. For lower-resolution games generate at 1536×864 and scale
down in the engine or with `hi-post pixelize` (pixel-art projects).

## Review

`$SKILL_DIR/guides/qa.md`, "Concept art and scenes"; for layers, the stacked composite.

# tiles — seamless textures and tile sets

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.
Read `$SKILL_DIR/guides/prompting.md` first. Findings (Fn) are in `$SKILL_DIR/reference/calibration.md`.

## A. One seamless texture

### 1. Generate

```bash
hi-gen gen --n 3 --out assets/gen/tiles/cobble/raw --name cobble --prompt \
  "A seamless tileable texture of <material> seen from directly above, flat even lighting, no shadows from outside, no borders, no vignette, uniform detail across the whole image. <STYLE clause>"
```

1024×1024, ≈5 s each. No `--alpha`. Avoid single eye-catching features (one big crack, one
flower): they show as a grid when tiled.

### 2. Test — the prompt alone does not make it seamless (F8)

```bash
hi-post tile raw/cobble_<seed>.png --preview work/cobble_2x2.png
```

Open the preview and look **along the joins** (the middle cross). `tile` prints a seam ratio;
above 1.5 is a hard seam (brightness or colour step). At or below 1.5 it only means "no hard
seam" — cut or mismatched shapes are invisible to the number (F9). Your eyes decide.

### 3. Repair the wrap edge

Shift the image by half so the old edges cross the middle, then repaint that cross:

```bash
hi-post tile raw/cobble_<seed>.png --offset work/cobble_off.png --seam-mask work/cobble_mask.png
hi-gen gen --init work/cobble_off.png --mask work/cobble_mask.png --n 3 \
           --prompt "<the same texture prompt>" --out raw --name cobble_fix
hi-post tile raw/cobble_fix_<seed>.png --preview work/cobble_fix_2x2.png
```

The result's outer edges are the original's interior, so it wraps (measured: the wrap edge
looked continuous). The repainted cross is where to look now: in the one measured run a few
odd, cut stones remained in the band. If so, try another seed, a wider band (`--band 192`), or
run the same repair once more on the result. Stop when the 2×2 preview shows no join and say
how many passes it took.

Inpainting touches the whole image slightly (mean difference ≈4 of 255 outside the mask on a
texture). That is invisible but it means the file is not pixel-identical outside the mask.

### 4. Finish

Copy the accepted file to `final/`. For pixel-art projects: `hi-post pixelize final/x.png --out
final/px --cell 64x64 --palette assets/gen/STYLE.hex` and tile-test the small version again —
shrinking can reopen a seam.

## B. A tile set (ground, edges, corners, platforms)

Ask for a grid in one image so all tiles share scale, light and palette (F1 — measured for
characters and for a 3×3 icon grid; for terrain tiles this is untested):

```text
A game tile set for a side-scrolling platformer, sixteen separate square tiles arranged in a
4 by 4 grid with wide empty gaps between them: <list the tiles: grass top, grass left edge,
grass right edge, dirt fill, …>. Each tile a perfect square, same size, seen straight on, no
perspective. <STYLE clause>
```

```bash
hi-gen gen --alpha --size 2048x2048 --prompt-file work/tileset.txt --n 3 --out raw --name tileset
hi-post alpha raw -o work/clean
hi-post slice work/clean/tileset_<seed>.png --out work/tiles --expect 16
```

Then be strict: generated tiles are **not** guaranteed square, equal, or edge-compatible.

- Squareness and size: `hi-post check work/tiles` (content sizes should match within a pixel
  or two); crop/resize deliberately with `normalize --anchor center --cell 256x256 --scale each`
  (here equal size *is* the intent) and look.
- Edge compatibility between neighbours (grass top next to grass top) is the seamless problem
  again, per pair. Test the repeating ones with `hi-post tile`; repair as in A.3.
- Pack with `hi-post pack work/tiles -o final/tileset.png --cols 4 --extrude 2 --padding 2 --pivot center`
  — extrude stops neighbouring tiles bleeding into each other when the engine filters.

Say plainly in the report which tiles were tested against which.

## Review

`$SKILL_DIR/guides/qa.md`, "Tiles and textures".

# edit — change an image that already exists

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.
Findings (Fn) are in `$SKILL_DIR/reference/calibration.md`.

Never write over the source. Results go to a new name; the source's sidecar stays with it.

## Choose the mechanism

| Goal | Mechanism | Status here |
|---|---|---|
| Enlarge a pick, restyle it, push it toward a prompt — keeping the layout | **image-to-image**: `--init IMG --strength S` | measured |
| Redraw one region, keep everything else | **inpaint**: `--init IMG --mask MASK` | measured |
| Put the same subject into a *new* picture or pose | **reference**: `--ref IMG` | needs `probe --deep` → `reference editing = yes`; unmeasured |
| Remove a background | `--alpha` at generation; else `hi-post alpha` | measured (native alpha) |

## Image-to-image

```bash
hi-gen gen --init in.png --strength 0.35 --tier 2k --ar 16:9 --prompt-file prompt.txt --out out --name bigger
```

- The prompt describes the **wanted result in full** (usually the image's original prompt:
  read it from the sidecar, `prompt_original`).
- `--strength`: how far the result may move from the input. Measured: 0.35 keeps the picture
  and re-renders detail; 0.6 keeps the layout, changes details; 0.7 over a pencil sketch kept
  layout and labels while adding colour. Not measured: below 0.3, above 0.7.
- The input is resized to the output size, so this is also the way to go from 1k to 2k (F6).
- Keep the aspect ratio of the input.

## Inpaint

```bash
hi-post mask in.png -o work/mask.png --box 600,540,830,960 --grow 16     # white = repaint
hi-gen  gen --init in.png --mask work/mask.png --size <same as in.png> --prompt-file prompt.txt --out out --name fixed
```

- Masks: `--box X0,Y0,X1,Y1`, `--ellipse …`, or whole sliced frames with `--slices slices.json
  --index N`; `--grow` adds a margin, `--feather` softens the edge, `--invert` keeps only the
  shapes.
- Find coordinates with `hi-post info` (content box) or from `slices.json`; do not guess them —
  build the mask, composite or view it, then generate.
- Prompt = the **whole image's** prompt; the model fills the hole to match its surroundings
  (F11). Change only the words about the masked thing when you want it different.
- Add `--alpha` when the source is a transparent asset, and use the **raw** generation as
  `--init`.
- Size must equal the source's size.
- Outside the mask the picture is kept but not bit-identical (≈0.5–5 of 255 mean difference).
- Verify: view source and result side by side (`hi-post contact a.png b.png …`).

## Reference editing (only when available)

```bash
hi-gen gen --ref anchor.png --alpha --tier 2k --prompt \
  "The same character as in the reference image, now <new pose/situation>. Same outfit, same colors, same proportions, same art style." \
  --out raw --name pose
```

- Up to 10 `--ref` images. Published advice: edit at the 2k tier.
- If the job fails with the hint about `--llm_vision`, the server cannot do this: use the other
  mechanisms and tell the user what the server lacks. Do not try to fix the server.
- First use on a given server: run one small case, compare with `hi-post check --anchor`, look,
  and record the outcome in `$SKILL_DIR/reference/calibration.md` (new dated row).

## Background removal on images that were not generated with `--alpha`

```bash
hi-post info img.png                       # border colour and how much of the edge it covers
hi-post alpha img.png -o cut.png --key auto            # flat backdrop, border-connected only
hi-post alpha img.png -o cut.png --key "#ff00ff"       # known key colour, removed everywhere
```

Keying needs a flat, single-colour backdrop (`border_share` near 100%). On a painted or
gradient backdrop it will be rough — regenerate with `--alpha` instead. Check edges on a
`hi-post contact` sheet; `--erode 1` removes a thin halo.

## Reproduce, don't edit

To get the same image again (lost file, other machine): `hi-gen regen path/to/image.json`. It
replays the recorded request and reports whether the result is byte-identical (measured: yes,
on the same server and model).

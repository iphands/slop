# Keeping a character (or a style) the same

Finding numbers (Fn) refer to `../reference/calibration.md`.

## What holds and what does not

| Situation | Same character? | Basis |
|---|---|---|
| Several figures inside **one** generated image | yes | measured, F1 |
| One region of an image repainted by **inpainting** | yes — it matches the rest of the image | measured, F11 |
| A second image with the same description and the **same seed** | **no** | measured, F2 |
| A second image with the same description, other seed | no | follows from F2 |
| A new image conditioned on a **reference image** (`--ref`) | expected yes — it is what the model is built for | documented; **not measured here** (needs the vision projector) |
| The same seed at another size | no — a different picture | measured, F6 |

So there are exactly three mechanisms. Use them in this order of preference. For animation
there is a fourth, built on the second: `verbs/animate.md` keeps the approved standing figure
in every canvas and repaints rendered pose guides beside it (F24).

## 1. One sheet (works today)

Everything that must match goes in one image: all animations of a character as rows of one
sheet; a whole icon set as one grid; a turnaround as one model sheet.

- Budget ≈400 px per figure. Tested: 4 in 2048×512, 12 in 2048×1536.
- When one sheet cannot hold everything, generate **several candidate master sheets** with
  different seeds, pick one, and then extend it by mechanism 2 or 3 — never by a fresh
  generation.
- The price: the character is chosen by the draw. Explore seeds until the character is right,
  then keep that sheet as the source of truth and record its seed in `CHARACTER.md`.

## 2. Inpaint into the sheet (works today)

To fix or replace a frame without losing the character:

```bash
hi-post mask SHEET.png -o work/mask.png --slices work/slices/slices.json --index 5 --grow 24
hi-gen gen --init raw/SHEET.png --mask work/mask.png --alpha --size <sheet size> \
           --prompt-file work/sheet_prompt.txt --seed <new seed> --out raw --name sheet_fix5
```

- The prompt is the sheet's **original prompt**, unchanged, or with only that frame's pose
  sentence rewritten.
- Size must equal the sheet's size.
- Use the **raw** sheet as `--init`, not a cleaned one, so alpha behaves as it did originally.
- Check afterwards that the other frames did not change: `hi-post slice --expect N` again and
  compare the contact sheets.

To **add** frames: enlarge the canvas first (paste the sheet into a bigger transparent image
with empty cells), mask the empty cells, inpaint. This is [untested] — try it on a copy and
look.

## 3. Reference images (needs `hi-gen probe --deep` → "reference editing = yes")

Not available on a server started without `--llm_vision`. When it is:

1. Make and approve an **anchor**: one clean, neutral, full-body image (`verbs/character.md`).
2. Every later generation carries `--ref anchor.png` and a prompt that names what stays:
   "The same character as in the reference image… same outfit, same colors, same proportions,
   same art style."
3. Up to 10 references. Useful second and third references: the turnaround sheet, and the
   previous frame of the animation.
4. Published advice is to edit at the 2k tier; 1k edits are reported over-sharpened.

None of step 2–4 has been run here. The first time it becomes available, validate it before
relying on it: one anchor, three poses, `hi-post check --anchor`, and look.

## Style across different subjects

A style is easier to hold than a character: it is carried by words.

- `STYLE.md` holds one style clause. Paste it **verbatim** as the last part of every prompt.
  Rewording it is the commonest cause of drift.
- Keep view, light direction and outline rule in the clause, not in individual prompts.
- For sets (icons, tiles, props), still prefer one grid per set: line weight and shading match
  better inside one image.
- For pixel art, consistency comes from the palette: `hi-post pixelize --palette STYLE.hex`
  snaps everything to the project's colours.

## Measuring drift

`hi-post check FRAMES --anchor ANCHOR.png` prints, per frame, the colour distance from the
anchor (0 = same colour make-up), height deviation, baseline, and centre. Flags above 0.30
colour distance or 12% height deviation deserve a look; a crouch or a jump legitimately changes
height. `hi-post onion` overlays all frames: one red line means every frame stands on the same
baseline.

Numbers do not see a changed face or a missing belt. Look at the contact sheet.

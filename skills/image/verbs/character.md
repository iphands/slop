# character — one approved anchor per character

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.
Read `$SKILL_DIR/guides/prompting.md` and `$SKILL_DIR/guides/consistency.md` first.
Findings (Fn) are in `$SKILL_DIR/reference/calibration.md`.

Output, in `assets/gen/characters/<slug>/`:

- `CHARACTER.md` from `$SKILL_DIR/templates/CHARACTER.md` — the description block, the anchor,
  its seed, the palette;
- `final/anchor.png` — the approved image every later asset is checked against;
- optionally `final/turnaround.png`.

## 1. Write the description block

3–5 sentences of **visible facts**, in a fixed order: build and proportions → head, face, hair →
outfit top to bottom with colours → items carried → one distinguishing mark. No mood, no
backstory, no style words (style lives in `STYLE.md`).

```text
a stout dwarf knight with a long red beard and swept-back red hair, teal plate armor with
brass rivets over a dark brown tunic, a brown leather belt with a square buckle, heavy brown
boots, and a long red cape
```

This text is frozen once approved. It is pasted verbatim into every prompt for this character.

## 2. Run `hi-gen probe --deep` and choose the method

| `reference editing` | Anchor is | Why |
|---|---|---|
| **NO** (no vision projector) | a **master sheet**: the character in every pose you will need, in one image | a later image would be a different character (F2); the sheet *is* the character (F1) |
| **yes** | a single neutral full-body image, used as `--ref` afterwards | documented method; unmeasured here — validate first (`guides/consistency.md`, mechanism 3) |

### Method A — master sheet (works today)

Decide the animations **now** (`verbs/sprites.md` has the pose sentences), because all of them
come from this one image. Then:

```bash
hi-gen gen --prompt-file work/sheet_prompt.txt --alpha --size 2048x1536 --n 4 \
           --out assets/gen/characters/dwarf/raw --name sheet
hi-post alpha   assets/gen/characters/dwarf/raw -o assets/gen/characters/dwarf/work/clean
hi-post contact assets/gen/characters/dwarf/work/clean -o assets/gen/characters/dwarf/work/candidates.png --thumb 900 --cols 1
```

≈20 s per 2048×1536 sheet on Turbo. Four seeds give four different characters: you are choosing
the character here. Keep `work/sheet_prompt.txt`; inpainting needs it later.

Pick the sheet where the character is right **and** the count of figures is right
(`hi-post slice … --expect N` tells you without cutting anything you keep: slice into a scratch
`work/try/`).

The anchor image is the neutral standing frame cut from that sheet:

```bash
hi-post slice work/clean/sheet_<seed>.png --out work/slices --expect 12
hi-post trim  work/slices/frame_01.png -o final/anchor.png --pad 8
```

### Method B — single anchor (when reference editing works)

```bash
hi-gen gen --alpha --ar 3:4 --n 4 --out raw --name anchor --prompt \
  "A full-body game character: <description block>, standing in a neutral pose, <view from STYLE.md>, arms slightly away from the body, centered, whole figure visible from head to feet. <STYLE clause>"
hi-post alpha raw -o work/clean && hi-post contact work/clean -o work/candidates.png --thumb 512
```

Pick, then `hi-post trim work/clean/anchor_<seed>.png -o final/anchor.png --pad 8`.

## 3. Review before anything is built on it

`$SKILL_DIR/guides/qa.md`: "Every image" and "Transparent assets". Then, specific to an anchor:

- every element of the description block is visible — go through it phrase by phrase;
- the view matches the game's camera exactly;
- hands, feet and face are clean (they are copied into everything);
- nothing is cropped; no shadow, no ground.

Show the user the candidates sheet and the chosen anchor. **Wait for approval** — every sprite
depends on it — unless they told you to decide.

## 4. Record it

Fill `CHARACTER.md`: description block, method, seed, size, model (from the sidecar), paths,
and the palette:

```bash
hi-post palette final/anchor.png -o final/palette.hex --colors 12 --swatch work/palette.png
```

## 5. Turnaround (optional)

- Method A: a turnaround cannot be added from a separate generation and still match. Either
  include front/side/back as a row of the master sheet from the start, or inpaint them into
  empty cells of the sheet ([untested], see `guides/consistency.md`).
- Method B: `--ref final/anchor.png` with the model-sheet prompt from `verbs/sketch.md`,
  starting "The same character as in the reference image…".
- For design communication only (no need to match pixel-for-pixel), a pencil model sheet from
  `verbs/sketch.md` is enough — say that it is a separate drawing.

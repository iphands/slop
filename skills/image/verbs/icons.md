# icons — item, ability and status icons

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.
Read `$SKILL_DIR/guides/prompting.md` first. Findings (Fn) are in `$SKILL_DIR/reference/calibration.md`.

Make a **set in one image**: line weight, shading and scale then match (F1), and a 3×3 grid of
nine named icons came back complete and separable on the first try (F10).

## 1. List the set

Write the items in reading order, each with its colour and material: "a red health potion, a
blue mana potion, an iron sword, a wooden shield, a gold key, a leather boot, a magic scroll, a
green gem, a bomb". Nine per sheet at 1024×1024 is measured; sixteen at 2048×2048 is untested.

## 2. Generate

```text
A sheet of nine separate game inventory icons arranged in a 3 by 3 grid with wide empty gaps
between them: <the nine items>. Each icon centered in its own cell, same size, nothing
touching. <STYLE clause>
```

```bash
D=assets/gen/icons/inventory
hi-gen gen --alpha --prompt-file $D/work/icons.txt --n 3 --out $D/raw --name icons
hi-post alpha $D/raw -o $D/work/clean
hi-post contact $D/work/clean -o $D/work/candidates.png --thumb 700
```

## 3. Slice and name

```bash
hi-post slice $D/work/clean/icons_<seed>.png --out $D/work/slices --expect 9
```

Frames come out row-major, i.e. in the order you listed them — **verify that by looking**, then
give them real names when normalising:

```bash
hi-post normalize $D/work/slices --out $D/work/icons --cell 128x128 --anchor center --xalign box --margin 6
hi-post contact  $D/work/icons -o $D/work/icons_64.png --thumb 64 --cols 9    # at game size
```

One shared scale keeps the set's relative sizes (a key stays smaller than a shield). If every
icon should fill its cell instead, add `--scale each` and say you did.

Copy to `final/` under item names (`potion_health.png`, …), or pack an atlas:

```bash
hi-post pack $D/work/icons -o $D/final/inventory.png --cols 3 --padding 2 --pivot center
```

The atlas names frames `frame_00…`; write the item ↔ index mapping in the report (or rename the
frame files before packing — the atlas uses the file stems).

## 4. More icons later, in the same style

A new sheet is a new draw: the style will be close (same clause) but not identical (F2 was
measured for characters). To extend a set exactly, inpaint into free cells of the original
sheet (`$SKILL_DIR/guides/consistency.md`, mechanism 2; untested for icons). When exact match is
not required, generate a new sheet with the same prompt frame and compare both contact sheets.

## Review

`$SKILL_DIR/guides/qa.md`, "Icons": each icon is the named item, in order, readable at game size.

# concept — concept art

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.
Read `$SKILL_DIR/guides/prompting.md` first. Findings (Fn) are in `$SKILL_DIR/reference/calibration.md`.

Concept art explores; it does not have to be game-ready. Work wide, then narrow.

## 1. Brief

One line each: what it is for (environment / character / prop / key art), the camera the game
uses, the mood, and what must be in frame. Missing and not inferable → ask once.

## 2. Explore — vary the idea, not only the seed

Write **3–5 different prompts** (different layout, time of day, dominant shape, palette), and
run each on 2 seeds at the 1k tier. Asking for variety inside one image does not work (F7).

```bash
hi-gen gen --prompt-file work/a.txt --ar 16:9 --n 2 --out assets/gen/concept/forge/raw --name a
hi-gen gen --prompt-file work/b.txt --ar 16:9 --n 2 --out assets/gen/concept/forge/raw --name b
hi-post contact assets/gen/concept/forge/raw -o assets/gen/concept/forge/work/contact.png --thumb 640
```

≈5–6 s per image on Turbo. Aspect: 16:9 environments and key art, 3:4 or 2:3 characters,
1:1 props.

Prompt skeleton:

```text
<Kind> concept art for a <genre/camera> game: <subject and setting>, <2–4 concrete elements>,
<scale cue>, <composition: foreground / midground / background, where the eye goes>,
<light and mood>. <STYLE clause>
```

Measured example (worked first try):

```text
Environment concept art for a side-scrolling game: a ruined dwarven forge hall carved into a
mountain, rivers of molten metal, huge chains and gears, a small lone knight on a stone bridge
for scale, dramatic depth, atmospheric haze. Hand-painted fantasy game art, warm palette, soft
rim light, crisp shapes.
```

## 3. Look, pick, say why

Open the contact sheet. Check against `$SKILL_DIR/guides/qa.md` ("Every image", "Concept art").
Show it to the user with your pick and one line per rejected candidate.

## 4. Final at 2k — from the pick, not a re-roll

The same seed at 2k is a **different picture** (F6). Keep the pick's composition with
image-to-image:

```bash
hi-gen gen --init raw/a_1234.png --strength 0.35 --ar 16:9 --tier 2k \
           --prompt-file work/a.txt --out assets/gen/concept/forge/final --name forge_hall
```

- `--strength 0.35` kept the composition closely (≈17 s); `0.6` kept the layout but redrew
  details (≈23 s). Start at 0.35.
- Open the result next to the pick and confirm it is the same picture.

## 5. Variations on a pick

- Same composition, other mood: `--init pick.png --strength 0.5` with the light/mood words changed.
- One region changed: `verbs/edit.md` (mask + inpaint).
- Characters and props for later sprite work: once a concept is approved, go to
  `verbs/character.md` — a concept painting is not an anchor.

## Report

Final path, seed, size, model; the contact sheet path; what was rejected and why.

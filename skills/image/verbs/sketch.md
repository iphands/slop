# sketch — line art, thumbnails, silhouettes, model sheets

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.
Read `$SKILL_DIR/guides/prompting.md` first. Findings (Fn) are in `$SKILL_DIR/reference/calibration.md`.

Sketches are cheap thinking tools. Generate at the 1k tier; ≈5–6 s each on Turbo.

## Kinds and their prompt skeletons

**Pencil / ink study** — one subject, exploratory:

```text
A loose pencil sketch on off-white paper of <subject>, <view>, construction lines visible,
confident line art, no color, no shading.
```

**Turnaround / model sheet** — one design from several sides, in **one image** so the views agree
(measured, incl. correct labels):

```text
A character design model sheet drawn in pencil on off-white paper: the same <character block>
shown three times in a row, front view, side view, back view, standing straight with arms
slightly away from the body, same height in all three views, loose construction lines, clean
confident line art, no color, no shading. Small handwritten labels "FRONT", "SIDE", "BACK"
under the figures.
```

Use `--ar 16:9`. For four views add "three-quarter view" and expect smaller figures.

**Thumbnail page** — many small roughs. One page yields near-identical figures (F7), so for
real exploration generate several *single-idea* sketches with different words, then lay them
out yourself:

```bash
hi-gen batch work/thumb_jobs.json      # one item per idea: silhouette, weapon, proportions differ
hi-post contact raw/ -o work/thumbs.png --thumb 384 --cols 3
```

A single generated page is fine when you want one idea shown six ways it happens to vary.

**Silhouettes** — shape language only:

```text
Six solid black silhouettes of <kind of thing> on a white background, arranged in a row with
wide gaps, each a clearly different shape, no interior detail, no gray.
```
[untested — verify the "different" part; fall back to separate generations]

**Prop / weapon callouts** — orthographic, flat:

```text
A technical design sheet of <prop>: front view and side view next to each other, flat
orthographic drawing, clean ink lines on white paper, no perspective, no shading.
```
[untested]

**Expression sheet**: "the same character's head shown six times in two rows of three: neutral,
happy, angry, surprised, hurt, determined". Same-image consistency holds for full figures (F1);
for heads it is [untested].

## Paper or transparent

Default is on paper — it reads as a sketch. For line art to overlay on something, use `--alpha`
and say "black ink line art" without naming paper, then `hi-post alpha`.

## From sketch to colour

Image-to-image over the sketch, prompt describing the coloured result in full:

```bash
hi-gen gen --init raw/sheet_5.png --strength 0.7 --ar 16:9 --prompt-file work/colored.txt \
           --out raw --name sheet_color
```

Measured once (F13): layout and labels were kept, but only two of the three figures were
coloured. Check every figure; raise the strength or name each view's colours if some stay
uncoloured. Treat the result as a colour study, not as a consistent character — for that,
`verbs/character.md`.

## Review

`$SKILL_DIR/guides/qa.md`, "Sketches and model sheets". The thing to verify on a turnaround is
that the three views show **one design**: compare belt, plates, hair and proportions view by view.

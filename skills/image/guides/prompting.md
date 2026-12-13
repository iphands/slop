# Prompting Qwen-Image-2.1 for game assets

Tags: **[measured]** = seen on this server (`../reference/calibration.md`, finding numbers Fn) ·
**[doc]** = published by the model's authors or packagers · **[untested]** = an expectation.

## Shape of a prompt

Plain sentences, no tag lists [doc]. Four parts, in this order:

1. **What it is** — the kind of image: "A sprite sheet of one game character…", "Environment
   concept art for a side-scrolling game: …", "A sheet of nine separate game inventory icons…".
2. **The subject** — the fixed description block. For a character this is copied verbatim from
   `CHARACTER.md` every time: build, face, hair, outfit, colours, items.
3. **The arrangement** — view, pose or per-frame poses, layout, spacing, what must not appear.
4. **The style clause** — copied verbatim from `STYLE.md`.

Collapse it into one paragraph; hi-gen collapses whitespace anyway. Put a long prompt in a file
and pass `--prompt-file`.

## Rules that came from measurement

- **State exclusions as words in the prompt.** On the Turbo weights CFG is 1 and a negative
  prompt does nothing [measured]. Write "No ground, no floor line, no shadows, no text, no
  numbers." at the end of the arrangement part.
- **Never name a ground.** "feet on the same ground line" drew a line through all figures (F4).
  Alignment is `hi-post normalize`'s job, not the prompt's.
- **Describe every frame.** "Frame 1: right leg stretched far forward, left leg far back. Frame
  2: legs together under the body…" gives distinct poses; "a walk cycle" gives one pose four
  times (F3). Use the extremes of the motion; in-betweens come out as near-copies.
- **Ask for separation.** "Wide empty gaps between the figures, nothing touching." Figures that
  touch cannot be cut apart.
- **Say "identical" out loud.** "Identical character, identical size and colors in every frame,
  full body." (F1 used this wording.)
- **One image for everything that must match.** A second image is a second character, even with
  the same words and seed (F2). Put all poses that must agree in one sheet.
- **Variety needs separate prompts.** Asking for "six different ideas" in one page gives six of
  the same (F7). Change the words between generations: silhouette, weapon, proportions, mood.
- **Say the count and the layout twice, in two ways**: "drawn twelve times in three rows of
  four", then row by row.
- **Name every item in a set**: "a red health potion, a blue mana potion, an iron sword, …" (F10).
- **Check the picture against the prompt, item by item.** A stated shield was once left out (F14).
- **"No X" is weak.** "no breath clouds" did not stop breath puffs; removing the word that
  causes them ("breathing") did (F16). Prefer not mentioning the cause over forbidding the effect.
- **Repeat carried items per row.** An item is drawn only where it is mentioned (F17).

## Transparency

Use `--alpha`; do not write the sentences yourself. It wraps the prompt as the authors
recommend [doc] and it works [measured]. Then always `hi-post alpha`, because the raw alpha is
≈1–16 in the background and ≈232–254 inside the figure, not 0 and 255.

Do not describe a background colour in an `--alpha` prompt, and do not ask for shadows, glows on
the floor or dust: they come back as half-transparent smears attached to the figure.

Opaque assets (concept art, textures, scenes): leave `--alpha` off. If a subject on a plain
backdrop must be cut out later, prefer regenerating with `--alpha` over keying.

## Text in the image

Put the exact text in double quotes and say where it goes: `Small handwritten labels "FRONT",
"SIDE", "BACK" under the figures.` [measured, 1 sample]. Short words, few of them. Read the
result letter by letter. On base weights remove `text` from the negative (`--neg`).

## View and camera words that the model understands [measured where marked]

| Want | Say |
|---|---|
| Platformer sprite | "side view facing right" [measured] |
| Top-down RPG sprite | "top-down three-quarter view, seen from above and in front" [untested] |
| Isometric | "isometric view, 30-degree angle" [untested] |
| Model sheet | "front view, side view, back view… same height in all three views" [measured] |
| Texture | "seen from directly above, flat even lighting, no borders, no vignette" [measured] |
| Prop / icon | "three-quarter view", "centered in its own cell" [measured] |
| Scene | "for a side-scrolling game", "dramatic depth, atmospheric haze" [measured] |

Sprites face **right**; mirror in the engine for left. Never generate both directions.

## Style clauses that produced a clear look [measured]

- `Clean cel-shaded cartoon style, bold dark outlines, flat colors.`
- `Hand-painted fantasy game art, warm palette, soft rim light, crisp shapes.`
- `…drawn in pencil on off-white paper… loose construction lines, clean confident line art, no color, no shading.`
- `…rough thumbnail sketches in black ink and gray marker… on white paper.`

For art that will be pixelised, ask for what survives shrinking [untested, follows from F12]:
"simple shapes, large clear forms, very few flat colors, no gradients, no fine detail, thick
outline".

No "4K, ultra HD, masterpiece" suffixes: nothing documents them for 2.1 [doc] and none were
needed here.

## Sizes

`hi-gen sizes` prints the table. 1k tier for drafts (≈5 s), 2k for finals (≈20–28 s) [measured].
A picture does not survive a size change with the same seed (F6): to enlarge a pick, use
image-to-image (`verbs/edit.md`).

Sprite layouts that worked [measured]: 2048×512 for one row of 4; 2048×1536 for 3 rows of 4.
That is ≈400 px per figure. More frames per row or 2K sheets are [untested]: check the count
with `hi-post slice --expect N` and look.

## Editing prompts

- Reference editing (`--ref`): short imperative about what changes, plus what stays: "The same
  character, now crouching. Same outfit, same colors, same proportions, same art style." [doc
  for the form; untested here — this server has no vision projector]
- Inpainting (`--init --mask`): repeat the **whole original prompt** of the image, not a
  description of the patch; the model fills the hole to match (F11).
- Image-to-image (`--init --strength`): the prompt describes the wanted result in full.

# ui — panels, buttons, frames, logos, lettering

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.
Read `$SKILL_DIR/guides/prompting.md` first.

**Almost nothing in this file has been measured on this server** — only that quoted text was
rendered correctly once, and that grids of separate objects slice well. Treat the prompts as
starting points and judge every result by eye. Report it as untested ground.

## What the model is for, and what code is for

| Generate | Do in code / the engine instead |
|---|---|
| Ornamental frames, panel textures, button art, emblems, logos, title lettering | Layout, exact sizes, hover/pressed states by tint, any text that changes or is localised |

A generated button with baked-in "START" cannot be translated or resized. Generate the blank
button and draw text in the engine, unless it is a logo.

## Elements

**Panel / window frame** (for 9-slice scaling):

```text
A game UI panel: a rectangular frame with ornate <material> border and a plain flat <colour>
center, straight edges, identical corners, no text, no icons, seen straight on. <STYLE clause>
```

`--alpha`, 1024×1024. For 9-slicing the borders must be straight and the centre flat: check
that by looking, then note the border thickness in pixels (`hi-post info` gives the content
box; measure the border in the image) for the engine's slice margins. A generated frame is
rarely perfectly symmetric — say so if it is not.

**Button set** in one image (same style across states):

```text
A sheet of four separate game UI buttons in a 2 by 2 grid with wide gaps: a blank <colour>
button, the same button glowing, the same button pressed darker, the same button grayed out.
Same size and shape, no text. <STYLE clause>
```

Slice with `--expect 4`, normalise with `--anchor center --xalign box`.

**Bars, slots, cursors, badges**: same grid approach as `verbs/icons.md`.

**Logo / title lettering**:

```text
A game title logo: the words "EMBER FORGE" in bold chiseled metal letters with glowing orange
cracks, centered, no other text. <STYLE clause>
```

`--alpha`, `--ar 16:9`. Put the exact words in double quotes. Read the result **letter by
letter**; a wrong letter means a new seed, not a fix. Keep titles to a few short words. On base
weights pass `--neg` without the word `text`.

## Review

`$SKILL_DIR/guides/qa.md`, "Every image" and "Transparent assets", plus: spelling; straight
edges; symmetric corners; readable at the size the game shows it (`hi-post contact --thumb`
at that size).

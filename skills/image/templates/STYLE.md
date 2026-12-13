# Art style — {{PROJECT}}

Written by `/hands-image style` on {{DATE}}. Every generated asset pastes the **style clause**
below verbatim as the last part of its prompt. Changing it changes every future asset: add a
dated line to History instead of editing silently.

## Style clause (frozen text)

```text
{{STYLE_CLAUSE}}
```

## Camera

| | |
|---|---|
| Game view | {{side view / top-down three-quarter / isometric}} |
| Sprite view sentence | `{{e.g. side view facing right}}` |
| Sprites face | right (mirror in the engine for left) |
| Light | {{e.g. from the upper left, soft rim light}} |

## Always exclude (words in the prompt)

```text
No ground, no floor line, no shadows, no text, no numbers.
```

{{project-specific exclusions}}

## Sizes

| Asset | Shown in game at | Master size (generate / normalise at) |
|---|---|---|
| Character frame | {{e.g. 80 px tall}} | {{e.g. `normalize --height 160`}} |
| Tile | {{e.g. 64×64}} | {{1024×1024, scaled down}} |
| Icon | {{e.g. 48×48}} | {{`normalize --cell 128x128`}} |
| Background | {{e.g. 1920×1080}} | {{2752×1536}} |

## Pixel art

{{No. / Yes: cell sizes, colour count, outline colour, palette file `STYLE.hex`.}}

## Palette

{{Named colours with hex, or "free". For pixel art: `hi-post pixelize --palette STYLE.hex`.}}

## Proven on

| Subject | File | Seed | Model |
|---|---|---|---|
| {{hero}} | {{path}} | {{seed}} | {{from the sidecar}} |
| {{a prop}} | {{path}} | {{seed}} | {{…}} |

## History

- {{DATE}} — clause chosen from {{N}} candidates ({{contact sheet path}}). Rejected: {{one line each, with reason}}.

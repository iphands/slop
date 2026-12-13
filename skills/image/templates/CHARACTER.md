# Character — {{NAME}}

Written by `/hands-image character` on {{DATE}}. Approved by {{who}} on {{date}}.

## Description block (frozen text — paste verbatim into every prompt)

```text
{{3–5 sentences of visible facts: build → head, face, hair → outfit top to bottom with colours → items → one distinguishing mark}}
```

## Source of truth

| | |
|---|---|
| Method | {{A: master sheet (no reference editing on the server) / B: single anchor + `--ref`}} |
| Anchor image | `{{final/anchor.png}}` |
| Master sheet (method A) | `{{raw/sheet_<seed>.png}}` — prompt in `{{work/sheet_prompt.txt}}` |
| Seed | {{seed}} |
| Size | {{e.g. 2048x1536}} |
| Model | {{from the sidecar: server_model.name}} |
| Palette | `{{final/palette.hex}}` |

A new generation with the same words and seed is **not** this character. New poses come from
inpainting into the master sheet, or from `--ref` with the anchor when the server supports it.

## Animations

| Name | Frames | Row / indices | fps | Loop | Pose sentences |
|---|---|---|---|---|---|
| idle | 4 | 0–3 | 4 | yes | {{…}} |
| walk | 4 | 4–7 | 8 | yes | {{…}} |

## Sheets built from this character

| Sheet | Atlas | Cell | Frames repaired by inpainting |
|---|---|---|---|
| `{{final/x.png}}` | `{{final/x.json}}` | {{170x168}} | {{none / 5 (seed 31)}} |

## Known flaws

{{What is wrong or unverified and was accepted, e.g. "idle frames have breath puffs", "motion judged from stills only".}}

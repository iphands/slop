# probe — what can the server do right now?

`hi-gen` below means `$SKILL_DIR/bin/hi-gen`.

Run this at the start of every session and again whenever a generation behaves unexpectedly
(times double, results change character): **the loaded model can change between sessions**.

```bash
hi-gen probe            # identity, model, limits, defaults, features — instant
hi-gen probe --deep     # plus two real 512px generations (~5 s): transparency? reference editing?
```

Run `--deep` before `character`, `sprites` or `edit`, because those choose their method from it.

## Reading the output

| Line | Meaning for the work |
|---|---|
| `model: …  [Turbo: …]` | Turbo weights: fixed 8 steps, CFG 1, negative prompts inert, ≈5 s per 1k image. Exclusions must be words in the prompt |
| `model: …` (no Turbo tag) | base weights: steps and CFG are yours to set; a negative prompt works. Not calibrated here — expect softer, slower results and check `reference/calibration.md` |
| `defaults:` | what the server uses when hi-gen sends nothing |
| `features: ref_images=yes` | the route accepts references. It does **not** mean editing works |
| `deep: alpha output = yes` | `--alpha` gives real transparency |
| `deep: reference editing = NO` | the server has no vision projector. Use the one-sheet and inpaint methods (`$SKILL_DIR/guides/consistency.md`); do not attempt `--ref` |
| `deep: reference editing = yes` | `--ref` runs. It is **unmeasured** on this setup: validate on one small case before building on it |
| `cancel_generating=no` | a running job cannot be stopped; think before submitting 2k batches |

## When it fails

| Exit | hi-gen says | Tell the user |
|---|---|---|
| 3 | no answer from the URL | the image server is not running at that address. Do not start one |
| 4 | "…is a llama.cpp chat server…" | that port is serving a text model, not the image model |
| 4 | "…not sd-server" | something else is on that port |

In each case stop the generation work, report the exact line, and carry on only with what needs
no server (prompts, `STYLE.md`, post-processing of images that already exist).

Another URL: `HANDS_IMAGE_URL=http://host:port hi-gen probe` or `hi-gen --url … probe`.

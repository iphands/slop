# Qwen-Image-2.1 — facts and presets

Tags: **[doc]** = read in a published source, not yet seen on this server · **[measured]** = seen
here, with the run recorded in `calibration.md` · **[choice]** = this skill's own default.
Replace a `[doc]` tag only when a measurement exists.

Sources: HF `Qwen/Qwen-Image-2.1` card (HF) · Unsloth GGUF card and docs (UN) · stable-diffusion.cpp
`docs/models/qwen_image_2.1.md` (SD). All read 2026-12-13.

## What it is

| | |
|---|---|
| Kind | one set of weights for text-to-image **and** image editing [doc HF, SD] |
| Size | 7B-parameter generator, 32 single-stream DiT layers [doc HF] |
| Text encoder | Qwen3-VL-8B-Instruct (GGUF ok) [doc SD, UN] |
| VAE | `qwen_image_2.1_vae_bf16.safetensors` only — older Qwen-Image / Wan VAEs do not fit; compresses ×16 [doc SD] |
| Editing needs | the Qwen3-VL **vision projector** passed as `--llm_vision` (mmproj) [doc SD] |
| Licence | "Qwen Research License Agreement" — **not read by this skill's author**; check before commercial use [doc HF] |

## Capabilities

- Up to **10 reference images**; preserves identity of people and products [doc HF].
- Local edits by circles, painted annotations, or a separate mask [doc HF].
- **Native transparency**, chosen by the prompt, not by a switch [doc HF, SD]:
  `This is an RGBA image with transparency. <description>. The image has alpha channel and the
  background is transparent.` Works for generation and editing. Alpha survives only in PNG/WebP.
- Renders text in images; put the wanted text in double quotes [doc HF].
- **No ControlNet** [doc UN]. Pose is steered by words and references only.
- Not documented as abilities: sprite sheets, exact grids, pixel-exact art, layered output.
  Treat every multi-figure layout as approximate and slice by content (`hi-post slice --auto`).

## Sizes

Width and height divisible by 32 [doc SD]. Server limits come from `hi-gen probe`.

| Aspect | `--tier 1k` | `--tier 2k` (native) |
|---|---|---|
| 1:1 | 1024×1024 | 2048×2048 |
| 4:3 | 1152×864 | 2400×1792 |
| 3:4 | 864×1152 | 1792×2400 |
| 3:2 | 1248×832 | 2528×1696 |
| 2:3 | 832×1248 | 1696×2528 |
| 16:9 | 1536×864 | 2752×1536 |
| 9:16 | 864×1536 | 1536×2752 |

1k table [doc UN], 2k table [doc HF]. Other sizes are allowed; hi-gen rounds to a multiple of 32
and prints the size it used. Wide strips for sprite rows (e.g. 2048×512) are **untested** — the
`sprites` verb says how to check them.

## Sampling settings — sources disagree

| Source | Steps | CFG | Sampler | Note |
|---|---|---|---|---|
| SD guide, Unsloth GGUF card | 20 | 6.0 | euler | sd-cli text-to-image example; **your launcher's defaults** |
| Unsloth desktop default | 25 | 1.0 | — | "negative prompt has no effect at guidance 1", shift 0.69 |
| HF diffusers example | 40 | not given | — | |
| Unsloth sd-cli edit | 25 | 1.0 | euler | at 2048×2048 |
| Turbo weights only | 8 | 1.0 | euler | needs the fixed sigma list below |

Unsloth also reports that edits at 1024 come out over-sharpened and over-saturated, and
recommends 2048 for editing [doc UN]. Not confirmed here.

Because of the disagreement the presets below send **no steps and no CFG unless you ask**, so the
server's configured defaults apply until `calibration.md` says what is best on this machine.

## hi-gen presets [choice]

| Preset | Sends | For |
|---|---|---|
| `draft` (default) | tier 1k; nothing else | exploring, many seeds |
| `final` | tier 2k; `sample_steps` 30 | the keeper |
| `turbo` | `sample_steps` 8, `txt_cfg` 1.0, `sample_method` euler, turbo sigmas | **only** when the loaded model is the Turbo weights |

Turbo sigmas [doc SD]: `1.0, 0.978453, 0.95418, 0.926626, 0.89508, 0.845148, 0.704534, 0.414568, 0.0`.
Do not use base-model step counts with Turbo, or the Turbo list with base weights [doc UN].

A negative prompt only acts when CFG > 1 [doc UN]. Default negative [choice], used when `--neg`
is not given and the request sets CFG above 1 or leaves CFG to the server:

```text
blurry, low quality, jpeg artifacts, watermark, signature, text, cropped, out of frame, extra limbs, deformed hands
```

Pass `--neg ""` to send none. Drop `text` from it when the asset should contain lettering.

## Memory and speed

Unsloth figures for Q4_K_M with encoder and VAE in stable-diffusion.cpp: about 9.1 GB VRAM for
generation, 10.2 GB when editing; "estimates, not tested minimums" [doc UN]. Fewer steps are
faster but do not lower memory [doc UN]. Timings on this hardware: see `calibration.md`.

## Prompting facts (details in `../guides/prompting.md`)

- Every published example is plain natural-language sentences; no tag syntax is documented [doc HF, UN].
- No "magic suffix" is documented for 2.1. The "Ultra HD, 4K, cinematic composition" suffix belongs
  to the first Qwen-Image; do not add it by habit.
- Edit instructions are short imperatives: `Change the background to a sunset beach.` [doc HF]
- Prompt language, ideal length, and prompt rewriting are not documented for 2.1.

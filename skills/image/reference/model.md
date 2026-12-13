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
- **Native transparency**, chosen by the prompt, not by a switch [doc HF, SD] **[measured]**:
  `This is an RGBA image with transparency. <description>. The image has alpha channel and the
  background is transparent.` (`hi-gen --alpha` adds both sentences.) Alpha survives only in
  PNG/WebP. The raw alpha is soft at both ends — clean it with `hi-post alpha` [measured].
- Renders text in images; put the wanted text in double quotes [doc HF] [measured, 1 sample].
- **No ControlNet** [doc UN]. Pose is steered by words and references only.
- Not documented as abilities: sprite sheets, exact grids, pixel-exact art, layered output.
  In practice it draws multi-figure sheets well, with one consistent character per image
  [measured, calibration F1], but never on an exact grid: slice by content (`hi-post slice`).
- Image-to-image and masked inpainting work without the vision projector [measured].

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
and prints the size it used. Sprite sizes that worked [measured]: 2048×512 (one row of 4),
2048×1536 (3 rows of 4). The same seed at a different size is a different picture [measured, F6].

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
server's configured defaults apply. Measured so far (see `calibration.md`): on the **Turbo**
weights CFG 1.0 is right, CFG 3–6 over-saturates and costs 60% more time, and the server's own
sigma list overrides any step count. The base weights have not been calibrated.

## hi-gen presets [choice]

| Preset | Sends | For |
|---|---|---|
| `draft` (default) | tier 1k; nothing else | exploring, many seeds |
| `final` | tier 2k; `sample_steps` 30 on base weights, nothing on Turbo | the keeper |
| `turbo` | `sample_steps` 8, `txt_cfg` 1.0, `sample_method` euler, turbo sigmas | Turbo weights on a server that was **not** started with the Turbo settings |

hi-gen reads the loaded model from `probe` and adapts: Turbo is recognised by "turbo" in the
model name.

Turbo sigmas [doc SD]: `1.0, 0.978453, 0.95418, 0.926626, 0.89508, 0.845148, 0.704534, 0.414568, 0.0`.
Do not use base-model step counts with Turbo, or the Turbo list with base weights [doc UN].

A negative prompt only acts when CFG > 1 [doc UN]. Default negative [choice], sent when `--neg`
is not given and the effective CFG (the request's, else the server default) is above 1 or unknown:

```text
blurry, low quality, jpeg artifacts, watermark, signature, text, cropped, out of frame, extra limbs, deformed hands
```

Pass `--neg ""` to send none. Drop `text` from it when the asset should contain lettering.
On Turbo (CFG 1) nothing is sent, so exclusions go in the prompt as plain words ("no shadows").

## Memory and speed

Unsloth figures for Q4_K_M with encoder and VAE in stable-diffusion.cpp: about 9.1 GB VRAM for
generation, 10.2 GB when editing; "estimates, not tested minimums" [doc UN]. Fewer steps are
faster but do not lower memory [doc UN]. Timings here [measured, Turbo]: ≈5 s at 1K,
≈20 s at 2048×1536, ≈28 s at 2752×1536.

## Prompting facts (details in `../guides/prompting.md`)

- Every published example is plain natural-language sentences; no tag syntax is documented [doc HF, UN].
- No "magic suffix" is documented for 2.1. The "Ultra HD, 4K, cinematic composition" suffix belongs
  to the first Qwen-Image; do not add it by habit.
- Edit instructions are short imperatives: `Change the background to a sunset beach.` [doc HF]
- Prompt language, ideal length, and prompt rewriting are not documented for 2.1.

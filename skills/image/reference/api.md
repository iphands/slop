# sd-server HTTP contract (what `bin/hi-gen` speaks)

Backend: `sd-server` from stable-diffusion.cpp. Source for everything here: upstream
`examples/server/api.md` on `master`, read 2026-12-13. **Nothing in this file has been observed
against a live server yet** — see `calibration.md` for what has been measured. A pinned container
image can be older than `master`, so the client probes instead of assuming.

Base URL: `$HANDS_IMAGE_URL` (default `http://cosmo.lan:8710`). No auth.

## Route families

| Family | Prefix | Use |
|---|---|---|
| Native async | `/sdcpp/v1/` | **what hi-gen uses** — jobs, progress, cancel, capabilities |
| OpenAI-compatible | `/v1/images/` | fallback when native routes are absent; synchronous |
| WebUI-compatible | `/sdapi/v1/` | not used |

## Native async API

### `GET /sdcpp/v1/capabilities`

| Field | Meaning |
|---|---|
| `model.name` / `.stem` / `.path` | loaded model |
| `supported_modes` | e.g. `["img_gen"]` |
| `features_by_mode.img_gen` | flags: `init_image`, `mask_image`, `control_image`, `ip_adapter_image`, `ref_images`, `lora`, `vae_tiling`, `hires`, `cache`, `cancel_queued`, `cancel_generating`, `preview` |
| `defaults_by_mode.img_gen` | server-configured defaults; `null` = left to the library |
| `output_formats_by_mode.img_gen` | e.g. `["png","jpeg","webp"]` |
| `samplers`, `schedulers` | accepted names |
| `loras[]` | `{name, path, display_path}` |
| `limits` | `min_width`, `max_width`, `min_height`, `max_height`, `max_batch_count`, `max_queue_size` |

Top-level `defaults`, `features`, `output_formats` are deprecated mirrors; read the `*_by_mode` ones.

`features_by_mode.img_gen.ref_images` says the *route* accepts references. It does not prove the
vision projector (`--llm_vision`) is loaded, which Qwen-Image-2.1 editing needs — a missing
projector shows up as a failed job. `hi-gen probe --deep` submits one tiny edit to find out.

### `POST /sdcpp/v1/img_gen` → `202`

```json
{"id":"job_…","kind":"img_gen","status":"queued","created":1775401200000,"poll_url":"/sdcpp/v1/jobs/job_…"}
```

Request body (every field optional except `prompt`; omitted = server default, `null` = clear):

```json
{
  "prompt": "…", "negative_prompt": "",
  "width": 1024, "height": 1024,
  "seed": -1, "batch_count": 1, "strength": 0.75,
  "init_image": null, "ref_images": [], "mask_image": null,
  "sample_params": {
    "sample_method": "euler", "scheduler": "discrete", "sample_steps": 20,
    "flow_shift": 0.0, "custom_sigmas": [],
    "guidance": {"txt_cfg": 6.0, "img_cfg": 6.0, "distilled_guidance": 3.5}
  },
  "lora": [{"path": "…", "multiplier": 1.0, "is_high_noise": false}],
  "vae_tiling_params": {"enabled": false},
  "preview": "none",
  "embed_image_metadata": true,
  "output_format": "png", "output_compression": 100
}
```

- Image fields take raw base64 or a `data:image/png;base64,…` URL.
- `init_image` and `ref_images[]` keep their alpha channel for models that support RGBA
  (Qwen-Image-2.1 is named as one); `mask_image` is 1 channel.
- LoRA only through the `lora` array. `<lora:name:1>` in the prompt is **not** parsed.
- `custom_sigmas` non-empty → its count minus one is the step count.
- `image_preprocess` is rejected; custom reference resizing needs a DGL program (not used here).
- Also accepted, unused by this skill: `clip_skip`, `control_*`, `ip_adapter_*`, `hires.*`,
  `cache_mode`, `cache_option`, `scm_*`, `preview_interval`.

Submission errors: `400` bad parameters / unsupported mode · `429` queue full · `503` no model
configured · `500` server exception.

### `GET /sdcpp/v1/jobs/{id}` → `200` / `404` / `410`

`status`: `queued` → `generating` → `completed` | `failed` | `cancelled`.

| Field | Notes |
|---|---|
| `created`, `started`, `completed` | Unix **milliseconds**; `(completed-started)/1000` = generation seconds |
| `queue_position` | integer |
| `progress.stage` | `queued`, `waiting`, `preparing`, `conditioning`, `sampling`, `vae_encode`, `vae_decode`, `upscaling`, `encoding`, … (tolerate unknown values) |
| `progress.completed` / `.total` / `.unit` | per **current pass**, not whole job; `null` when uncounted |
| `progress.elapsed_ms` | execution time, excludes queue time |
| `result.output_format` | final format |
| `result.images[]` | `{index, b64_json, generation_info}` |
| `error` | `{code, message}` on `failed` / `cancelled` |

Sampling reaching 100% is not completion: decode and encode follow. Poll until terminal.
`generation_info` is the executed DGL program as a string — **not JSON**. The resolved seed is
inside it; hi-gen avoids depending on that by always choosing the seed itself.
Completed jobs are kept `--completed-ttl-seconds` (default 600), then `410`.

### `POST /sdcpp/v1/jobs/{id}/cancel` → `200` / `404` / `409` / `410`

No body. Queued jobs cancel at once; a running job returns `cancel_requested: true` and stays
`generating` until its next checkpoint. Safe to repeat.

## OpenAI-compatible fallback

`POST /v1/images/generations` (JSON): `prompt`, `n`, `size` (`"WxH"`), `output_format`
(`png|jpeg|webp`), `output_compression`. Response: `data[].b64_json`.

`POST /v1/images/edits` (multipart): `prompt`, `image[]` (files; legacy `image`), `mask`, `n`,
`size`, `output_format` (`png|jpeg`). Uploads are **reference images** by default; with a mask
the first upload also becomes `init_image`.

Native fields ride inside the prompt and are stripped before generation:

```text
a cat <sd_cpp_extra_args>{"seed":7,"sample_params":{"sample_steps":20}}</sd_cpp_extra_args>
```

Synchronous, no progress, no cancel. `GET /v1/models` returns a single fixed entry
(`id: "sd-cpp-local"`, `owned_by: "local"`) — which is also how hi-gen tells an sd-server from a
llama.cpp server on the same port (`owned_by: "llamacpp"`).

## Server-side facts worth knowing

- One generation runs at a time; others queue (`--max-pending-jobs`, default 64).
- Request fields override server start-up options, which override model-recipe presets.
- Qwen-Image-2.1 on the legacy CLI path: sizes divisible by 32; the flow schedule is chosen from
  the resolution automatically, so `flow_shift` is normally left alone.

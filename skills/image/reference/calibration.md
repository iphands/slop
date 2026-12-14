# Calibration — what was actually measured

Everything here was run through `bin/hi-gen` / `bin/hi-post` and looked at. Each entry says which
model was loaded, because the server's model changed during the session. Add rows; do not edit
old ones — a new measurement that disagrees goes underneath with its date.

## Setup (2026-12-13)

| | |
|---|---|
| Server | `sd-server`, image `ghcr.io/leejet/stable-diffusion.cpp:master-cuda@sha256:bc12de38…`, `http://cosmo.lan:8710` |
| GPU | NVIDIA RTX PRO 6000 Blackwell (shared with an LLM server at the time) |
| Text encoder / VAE | `Qwen3-VL-8B-Instruct-UD-Q5_K_XL.gguf` / `qwen_image_2.1_vae_bf16.safetensors` |
| Vision projector | **none** (`--llm_vision` not passed; log: "no vision weights detected, vision disabled") |
| Model A (first minutes) | `qwen-image-2.1-Q8_0.gguf`, server defaults euler / 20 steps / CFG 6.0 |
| Model B (rest of session) | `qwen-image-2.1-turbo-Q8_0.gguf`, server-side Turbo sigma list, 8 steps, CFG 1.0 |

Times are wall-clock per image with 1 s polling, so ±1 s. Nothing was repeated N≥3 times: treat
the numbers as single observations, not benchmarks.

## API behaviour of this build (differs from upstream `master` docs)

| Observation | Consequence |
|---|---|
| Job `created/started/completed` are Unix **seconds**, not milliseconds | hi-gen reports wall time instead |
| No `progress` object, no `generation_info` (`"null"`) | no step progress; seed is known because hi-gen picks it |
| Capabilities: `cancel_generating=no`, `cancel_queued=yes` | a running job cannot be stopped; Ctrl-C only stops waiting |
| Limits 64..4096 px, queue 64, batch 8 | |
| Output is **always RGBA**, also for opaque pictures (≈98% opaque) | PNG mode is not evidence of transparency; hi-gen decodes and measures |
| A server started with `--sigmas` overrides `sample_steps` from the request (log: "set sample_steps to 8") | on Turbo, `--steps` is ignored |
| Failed edit returns only `generation_failed: generate_image returned no results`; the reason is in the server log | hi-gen appends the likely cause when the request carried images |
| Same request, same seed → byte-identical PNG (`hi-gen regen`, 1024², Model B) | sidecars really do reproduce |

## What works / what does not (Model B, Turbo, unless noted)

| Capability | Result |
|---|---|
| Text-to-image | works |
| Native transparency via `--alpha` | **works**. Background alpha comes back ≈1–16 (not 0) and the figure's interior ≈232–254 (not 255): always run `hi-post alpha` (floor 24, ceil 232) |
| Reference-image editing (`--ref`) | **fails on this server**: "Qwen Image 2.1 editing requires Qwen3-VL vision weights; provide --llm_vision or a combined encoder". Untested until the projector is loaded |
| Image-to-image (`--init --strength`) | works without the projector |
| Masked inpainting (`--init --mask`) | works without the projector; outside the mask the picture is kept (mean abs diff 0.5–0.7 of 255 on a sprite sheet, 3.4–4.7 on a texture) |
| In-image text | "FRONT" / "SIDE" / "BACK" labels came out spelled correctly (1 sample) |
| Model A | one image only (1024², ≈19 s including queue wait, noticeably softer than Model B). Not calibrated |

## Timings (Model B)

| Size | Seconds | Note |
|---|---|---|
| 1024×1024, 1152×864, 2048×512 | ≈5 | |
| 1536×864 | ≈6 | |
| 1024×1024 at CFG 3 or 6 | ≈8 | CFG > 1 runs the model twice per step |
| 2048×1536 | ≈20 | also with a mask (inpaint) |
| 2752×1536 | ≈28 | |
| 2752×1536 from a 1536×864 `--init`, strength 0.35 / 0.6 | ≈17 / ≈23 | fewer steps run at lower strength |

## Settings (Model B)

- **CFG**: 1.0 is right. Same seed at CFG 3 and 6: darker, over-saturated, blue cast, stray specks
  in the background, +60% time.
- **Steps**: fixed at 8 by the server; 10 / 20 / 30 requested → identical pixels.
- **Negative prompt**: inert at CFG 1 (expected from the docs; hi-gen does not send one).

## Findings that shape the workflows

| # | Finding | Evidence |
|---|---|---|
| F1 | **One image keeps one character.** A 2048×512 strip of 4 frames and a 2048×1536 sheet of 12 frames (3 rows: idle, walk, attack) each showed the same character in every frame | 4 sheets viewed |
| F2 | **A new image is a new character.** Same description + same seed in a second image gave a different rendering (other proportions, other view) | run strip vs 12-frame sheet, seed 5 |
| F3 | **Poses must be spelled out per frame.** "Four frames of a walk cycle" gave four near-identical poses; "Frame 1: right leg stretched far forward… Frame 2: legs together…" gave four distinct, correct ones | strips seed 11 vs seeds 21–23 |
| F4 | **Never mention a ground.** "feet on the same ground line" made the model draw a line joining all figures, which defeats content slicing. "No ground, no floor line, no shadows" removed it | strips seed 11 vs 21–23 |
| F5 | Figures in neighbouring rows can nearly touch (a raised axe under the feet above); the default merge gap joined two of them. `slice --expect N` now searches the gap | 12-frame sheet: 11 → 12 |
| F6 | **Same seed at another size is another picture.** The 2K render of a 1K pick had a different composition. Image-to-image from the pick (`--init`, strength ≈0.35) kept it | forge hall, seed 5 |
| F7 | "A page of six different thumbnails" returned six near-identical figures. Variety comes from separate prompts, not from asking for it inside one image | 1 sample |
| F8 | "Seamless tileable texture" is not seamless: the wrap edge cuts stones. Offset + seam-mask inpaint made the wrap edge continuous; the repainted band still showed a few odd stones | cobblestone, viewed at 2×2 |
| F9 | No number separated that seam from the texture's own mortar lines; `hi-post tile` reports hard seams only | ratios 1.36 / 0.66 on a visibly cut tile |
| F10 | A 3×3 grid of nine named icons came back complete, separated, and sliced to 9 | 1 sample |
| F11 | Inpainting one frame of a 12-frame sheet (mask = that frame's box + 24 px) redrew the same character in place and left the other 11 untouched | 1 sample, seed 31 |
| F12 | `pixelize` to 48 px / 16 colours from a detailed painted character loses the face (beard and skin merge). Needs a simpler source style or a larger cell | 12 frames viewed |
| F13 | Sketch → colour by image-to-image at strength 0.7 kept layout and labels but coloured only two of three figures | 1 sample |
| F14 | Prompt adherence is not total: "with a round wooden shield" was ignored once (Model A) | 1 sample |
| F15 | The written `sprites` procedure, run start to finish on a new character (mage, 3 candidates at 2048×1536): all three sliced to exactly 12; the chosen one normalised to a 174×168 cell with 0 `check` flags and one baseline in the walk onion | seeds 101–103 |
| F16 | "breathing in / breathing out" idle frames grow breath puffs, and adding "no breath clouds" to the prompt did **not** remove them (3 of 3 sheets). Rewording the idle row without the word "breathing" and inpainting one frame did remove it from that frame | seeds 101–103; repair seed 201 |
| F17 | A carried item is drawn only in the rows that mention it: the mage's staff appeared in the casting row and not in idle or walk (3 of 3 sheets) | seeds 101–103 |
| F18 | Inpainting one frame of a 2048×1536 sheet took ≈30 s in that run (≈20 s in the earlier one) | seeds 201, 31 |
| F19 | **A pasted figure carries identity into a new sheet.** A concept painting, cut out and pasted into one cell of an otherwise empty transparent canvas, with everything else masked and `--strength 1.0`, gave five more views of the same character (front, front-diagonal, side, back-diagonal, back): 3 of 3 seeds recognisably the same, 2 of 3 with every direction right | courier, 2048×1024, seeds 41–43 |
| F20 | **Where the kept figure sits decides whether the layout holds.** A kept reference *row* above two masked rows failed 6 of 8 (six figures per row, or only legs drawn under the references). A kept standing figure at the **start of each row**, followed by four masked cells (2 rows × 5 at 2560×1024, ≈18 s), gave the designed layout — but only for some seeds (82 on five of five canvases; 81, 83 drew six per row) | courier, seeds 51–85 |
| F21 | **Action poses resist back views.** "back view" in the sheet prompt gave back-facing run frames but front-facing slash frames. Re-inpainting only those cells, with the good row kept and the wording "seen from behind, the back of the cape toward the viewer, the face hidden", gave back views — with extra figures per row and occasional flaws (a clipped figure, a doubled blade, a missing shield) | courier N and NE |
| F22 | Rows that nearly touch vertically (a raised sword under the feet above) merge at any merge gap above 0; `slice --merge-gap 0 --min-area 0.15` separated every sheet of this layout | 8 sheets |
| F23 | Run cycles drawn this way have little pose variation between frames (the back view least); the four frames are closer to one pose than to a cycle | courier, all directions, stills only |

## Animation harness — pose guides and scoring (2026-12-13, Turbo weights)

Setup: `hi-pose` run cycle, side view, 8 frames, 400 px figure in 512 px cells; canvas of two rows,
each a kept standing courier followed by four guide cells (the F20 layout, 2560×1024); masked
image-to-image over the guide cells, seed 82; scored with `hi-post score` against the guides.
One seed, one direction: single observations.

| Run | Pose overlap | Leg overlap (min) | Motion vs guide (min) | Colour distance from anchor | Seen |
|---|---|---|---|---|---|
| dressed guide, strength 0.60 | 0.78 | 0.66 (0.54) | 1.04 (0.92) | 0.31 | pose exact; still looks like the mannequin |
| dressed, 0.65 and 0.70 | 0.68 | 0.58 (0.48) | 1.06 (0.84) | 0.30 | **identical to each other** |
| dressed, 0.75 | 0.60 | 0.46 (0.40) | 0.80 (0.43) | 0.18 | the courier; poses follow loosely, two near-copy frames |
| dressed, 0.90 | 0.26 | 0.21 (0.04) | — | 0.08 | guides ignored, 6–7 figures per row |
| grey mannequin guide, 0.75 | 0.60 | 0.45 (0.40) | 0.83 (0.50) | 0.21 | like dressed 0.75; at 0.60 it stays washed out |
| **two passes: 0.60, then 0.70 over that result** | 0.68 | 0.56 (0.43) | 1.07 (0.90) | 0.20 | the courier, tracking the guide outline; legs alternate |
| two passes: 0.60, then 0.60 | 0.73 | 0.61 (0.49) | 1.08 (0.90) | 0.24 | pose tighter, look slightly less finished, cape oversized |
| three passes of 0.60 | 0.70 | 0.59 (0.48) | 1.11 (0.91) | 0.21 | darker, more saturated; no gain |

| # | Finding |
|---|---|
| F24 | **Spike 0.2 is a go.** Image-to-image over a rendered pose guide makes the model draw the guide's pose in the character's look. This needs no reference editing |
| F25 | One pass trades pose against look; **two gentle passes get both** (0.60, then 0.70 starting from the first result) |
| F26 | On the 8-step Turbo weights strength has only about eight distinct levels: 0.65 and 0.70 gave byte-for-byte the same scores. Sweep in steps of 0.125 |
| F27 | Above ~0.85 the guides are ignored and the row layout breaks |
| F28 | The guide's shapes leak into the result: an oversized cape blob gave an oversized cape, a large head ball a large head. Guides must match the character's proportions |
| F29 | Frame-to-frame silhouette change alone does not separate real motion from alignment jitter: the old side-view run scored 0.33, the old back-view run (visibly near-copies) 0.10, the new guided run 0.44. Use the guide-relative numbers |
| F30 | The pure-Pillow guide renderer covered all eight directions and any camera pitch, so the Blender renderer in the plan was **not built** (spike 0.1 not run beyond confirming Blender starts headless) |

### The whole run sheet (same day): five directions, `hi-anim`, two passes 0.60 → 0.70

Three candidates per direction (six for the side view), ≈45 s per candidate. Scores of the chosen
sheet; "accepted" uses pose ≥ 0.50, legs ≥ 0.40, motion ≥ 0.55, facing, inconsistency ≤ 0.14.

| Direction | Seed | Pose | Legs mean (min) | Frames accepted | Seen |
|---|---|---|---|---|---|
| front (s) | 82 | 0.71 | 0.67 (0.61) | 7 of 8 (one near-copy frame) | faces the viewer; leg change is small at camera pitch 0 |
| front-diagonal (se) | 82 | 0.71 | 0.61 (0.46) | 8 of 8 | clear cycle |
| side (e) | 85 | 0.64 | 0.54 (0.39) | 7 of 8 | clear leg cycle; **shield and sword change place between frames** |
| back-diagonal (ne) | 84 | 0.67 | 0.61 (0.52) | 8 of 8 | back view, legs alternate |
| back (n) | 83 | 0.78 | 0.75 (0.66) | 8 of 8 | back view; small leg change at pitch 0 |

38 of 40 frames accepted. In the Godot demo the run plays at the atlas speed (stride 164 px per
cycle at 150 px standing height → 247 px/s); judged from a recorded clip's frames, not watched.

| # | Finding |
|---|---|
| F31 | **A silhouette cannot tell front from back.** For the front view 2 of 3 candidates were drawn from behind, and they scored *higher* on pose and legs than the correct one |
| F32 | Comparing chest/cape/face region colours with the guide did **not** separate them (correct 0.26, wrong 0.28 and 0.18): the short cape leaves the back tunic-coloured. Measuring **skin colour in the head area** did: guide 0.18, correct 0.16, wrong 0.00 and 0.05; back views 0.02–0.05 against a guide of 0.00 |
| F33 | The facing check gave false alarms on profiles (2 of 8 side-view frames) at a 0.4× threshold; profiles now use 0.25× |
| F34 | **Held props are the weak point.** In the side view the shield shows in front in some frames and behind in others, and the sword changes side; none of six candidates was clean. The colour-consistency number catches the large flips (0.17 against ≤ 0.08 on steady sheets) but not all of them |
| F35 | A frame borrowed from another candidate must be checked against the sheet it goes into: two borrowed frames that passed against their own sheet were a visibly different drawing in the base sheet |
| F36 | Until the part mask was drawn with the guide's outline, a guide scored only 0.84–0.88 against itself; the rows of the first table above were measured with that smaller mask and read slightly low |
| F37 | Front and back runs at camera pitch 0 change little from frame to frame (legs hide each other); a pitched camera would separate the feet but the standing figures would have to be redrawn at that pitch. Not tried |

**Planned but not built:** the Blender renderer (F30), the local VLM judge and its accuracy test,
the reference-editing strategy (server has no vision projector), upper/lower body layers with
mirrored half-cycles, `hi-bench`, and command-line `mirror` / `despeckle` / `normalize --root`
(those three exist only inside `hi-anim`). Walk, idle and slash guides render but no frames have
been generated from them.

## Not measured

Reference editing and everything built on it (anchor → poses, turnaround from an anchor) ·
Model A settings · more than 4 frames per row or more than 12 per sheet · sprites at 2K · whether walk frames 1
and 3 really show opposite legs (not decidable from a side-view still) · any animation in motion
(only stills were reviewed) ·
LoRA · JPEG/WebP output · the OpenAI-compatible fallback against a real server · queue-full (429)
behaviour on a real server · any import of the atlas files into a game engine.

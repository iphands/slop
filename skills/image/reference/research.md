# Research notes — AI sprite animation (read 2026-12-13)

What other pipelines do, and what this skill took from each. Claims are the sources' own unless
marked **[measured]** (see `calibration.md`). Vendor pages are marketing; treat their numbers as
unverified.

## What works elsewhere

| Source | Pose given as | Identity given as | Unit of generation | Notes |
|---|---|---|---|---|
| [SpriteForge](https://tantk.github.io/spriteforge-pipeline) (Qwen-Image-Edit-2511 + LoRA) | an existing 4×4 **template sheet** rendered from Blender / VRoid / Mixamo | one reference image | whole sheet, 1024² | LoRA trained on 100 pairs; output inherits template flaws; extreme poses distort; ~40 GB VRAM |
| [AnyPose](https://huggingface.co/lilylilith/AnyPose) (Qwen-Image-Edit-2511 LoRA) | a **photo/render of a person** in the pose | image 1 | one frame | weak on flat 2D styles; trained on Blender-posed 3D characters |
| [Posed Sprite Sheet Generator](https://comfy.icu/models/2206848/Posed-Sprite-Sheet-Generator) (Qwen Image Edit 2509) | a pose image | a character image | one frame | ComfyUI workflow, ~70 s per image on a 3080 |
| [OpenAI forum thread](https://community.openai.com/t/developing-sprite-sheets-with-gpt-image-2/1379831) | a **3D mannequin** as image 1 | reference as image 2 | **frame by frame** ("avoid generating a full sheet at once") | prompt: transfer the pose "WITHOUT MIRRORING", do not swap leading/trailing limbs; re-roll 2–3× |
| [Sprite Sheet Diffusion](https://arxiv.org/html/2412.03685v2) (Animate Anyone fine-tune) | OpenPose/DWPose sequence | reference via ReferenceNet | per frame | 152 action sequences; subject consistency 0.90; props and hair still fail |
| Video route: [Unity](https://docs.unity3d.com/Packages/com.unity.ai.generators@1.5/manual/Sprite/spritesheet-generation.html), [LoopSprite guide](https://loopsprite.pages.dev/extract/guide-ai-video-to-sprites.html) | motion in words (or a control clip) | first frame | a 2–4 s clip, sampled to 12–15 fps | locked camera; cut the loop before the start pose returns; "still drifts a little" |
| [PixelLab](https://www.pixellab.ai/docs/tools/create-8-rotations-pro) | skeleton tool; 8 rotations in one 3×3 grid | reference | grid | pixel art, ≤168 px frames |

## Lessons

1. **Pose is a picture, never words.** Whole-sheet-from-text and long per-frame prompts are
   reported failures (SpriteForge), and were ours (calibration F3, F23).
2. **3D-style mannequins beat stick figures** — "clear joints, shadows, and structure" (OpenAI
   thread). On a benchmark of visual instructions, stick-figure pose control scored 72/100 for
   the best closed model and 5–17 for open models
   ([VIBE](https://arxiv.org/html/2602.01851v1)).
3. **Left/right limb swap is the hardest failure.** Models read "left leg" as the leg on the
   left of the screen, or treat both legs as one.
4. **You cannot check sprites with a pose detector**: detectors "performed poorly on characters
   with exaggerated proportions" (Sprite Sheet Diffusion), and vision models "often miss errors"
   (OpenAI thread). This skill renders its own guides, so it knows the intended pose and scores
   against that instead **[measured: works for pose and legs; cannot tell front from back by
   silhouette — needs the per-part colour check]**.
5. **Guide and character proportions must match** or limbs distort (SpriteForge) **[measured, F28]**.
6. **Re-roll and pick** is normal practice; here it is automatic, by score.
7. **Video models give the smoothest motion.** The open route is a reference image plus a control
   clip (Wan VACE, supported by stable-diffusion.cpp: `control_frames`, `end_image` for loop
   closure). Not built here: no video model is hosted.

## What this model family supports

- Qwen-Image-2.1: up to 10 reference images; local edits by circles, painted annotations or
  masks; native RGBA ([README](https://raw.githubusercontent.com/QwenLM/Qwen-Image-2.1/main/README.md)).
  Pose-from-image is not documented for 2.1; on the 2509/2511 edit models it is done with LoRAs.
- stable-diffusion.cpp: reference editing needs `--llm_vision`; `<image:path>` markers can place
  images inside a prompt ([guide](https://raw.githubusercontent.com/leejet/stable-diffusion.cpp/master/docs/guides/prompt_images.md));
  LoRA through the `lora` request field; Wan I2V / FLF2V / VACE video
  ([guide](https://raw.githubusercontent.com/leejet/stable-diffusion.cpp/master/docs/models/wan.md)).
- Masked image-to-image needs none of that and is what `hi-anim` uses **[measured, F24–F25]**.

## Not pursued, and why

| Idea | Why not now |
|---|---|
| Blender-rendered guides | the Pillow renderer was enough for eight directions and any pitch (F30); revisit if lighting cues turn out to matter |
| Video backend (Wan VACE) | no video model hosted; designed as a strategy hook only |
| Training a template LoRA for 2.1 (SpriteForge-style) or a per-character LoRA | needs a dataset; this harness can now produce the guide/result pairs for one |
| Mocap (CMU, Mixamo) as motion source | licence terms are reported inconsistently; key poses are authored by hand in `motions/`; a user-supplied motion file can be passed to `hi-pose --motion PATH` |

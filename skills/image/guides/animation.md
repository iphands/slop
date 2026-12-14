# Animation: what the frames must do

For `verbs/animate.md`. The motions in `$SKILL_DIR/motions/` encode these; this file is for
judging results and writing new motions.

## Key poses

A cycle is built from four poses per step, two steps per cycle (8 frames):

| Pose | Body | Legs |
|---|---|---|
| **contact** | mid height | lead heel strikes ahead; trailing leg stretched behind |
| **down** | lowest: weight lands | lead knee bends and takes the weight |
| **passing** | rising | free leg swings past the standing leg, knee bent |
| **up** | highest | push off the back foot; in a run both feet leave the ground |

Then the same four with the legs exchanged. Arms swing opposite to the legs; the shoulders turn
against the hips; a run leans forward and has a flight phase, a walk always has a foot down.

What makes a cycle read: **the two contact frames are mirror images in the legs**, the body
rises and falls (never plant every frame on the same ground line), and the head moves little.

One-shot actions (attack): ready → **wind-up** (the opposite direction first) → strike →
**impact** (the frame the game applies the hit on: `hit_frame` in the motion file) →
follow-through → recover to ready.

## Frame counts and speed

| Motion | Frames | fps | Note |
|---|---|---|---|
| idle | 4 | 4 | a breath; almost nothing moves |
| walk | 8 | 10 | 6 is the minimum that still shows passing poses |
| run | 8 | 12 | 4 frames can only be the two contacts and two flights; it reads as a shuffle |
| attack | 6 | 12 | plays once; hold the last frame or return to idle |

Feet slide when the character moves at a speed that does not match the stride. `hi-pose`
measures the stride of each cycle and `hi-anim` writes `speed_px_per_s` into the atlas: use it,
or scale the animation's playback rate with the movement speed.

## Directions

Eight facings, five drawn (`s se e ne n`), three mirrored (`w sw nw`). A mirror swaps the hands:
a sword held in the right hand appears in the left. If that is unacceptable, generate the
mirrored directions as their own directions instead (more time, same method).

Camera pitch decides how much of a front or back run is visible: at pitch 0 the legs hide each
other and only their length changes; at 20–40° the feet separate on screen. The standing
anchors and the guides must use the same pitch.

## Writing a motion file

`motions/<name>.json`: curves of joint angles (degrees) against phase 0…1.

- `symmetric_half: true` — give one limb's curves (`hip`, `knee`, `foot`, `sh`, `el`); the left
  side plays the same curve half a cycle later. For cycles.
- `symmetric_half: false` — give each side (`hip_r`, `hip_l`, …). For idles and actions.
- `cycle: false` — a one-shot; curves hold their first and last values.
- `root`: `lean` (forward), `twist` (shoulders against hips), `flight` (height of the lowest foot
  as a fraction of body height). `stance`: the phase range in which a foot is planted.
- Angles: `hip` + swings the leg forward, `knee` + bends it back, `foot` + points the toe down,
  `sh` + swings the arm forward, `el` + bends the elbow, `sword_pitch` 0 = down, 90 = forward.

Render it and look before generating anything:

```bash
hi-pose render --motion motions/my.json --dirs e,se,s --out work/my_guides --style coded
hi-pose sheet work/my_guides -o work/my_guides/sheet.png --style coded   # right limbs red/orange, left blue/teal
```

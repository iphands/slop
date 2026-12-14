# Reviewing a result

You review by **looking**: build a sheet, open it with the Read tool, and go through the list
for that kind of asset. Say what you checked and what you saw. "Looks good" is not a review.

## How to look

```bash
hi-post contact  raw/                 -o work/contact.png  --thumb 512      # candidates side by side
hi-post contact  work/frames/         -o work/frames.png   --guides --cols 4  # frames: red = feet, blue = centre
hi-post onion    work/frames/         -o work/onion.png    --scale 2        # all frames overlaid
hi-post check    work/frames/ --anchor anchor.png                           # numbers
hi-post tile     tex.png --preview work/tile2x2.png                         # tiles: look at the joins
hi-post info     raw/x.png                                                  # transparency, content box
```

- A viewer that ignores alpha shows a transparent image on its hidden backdrop colour (it looked
  purple here). Judge transparency on a `contact` sheet, which draws a checkerboard.
- You cannot watch an animation. `hi-post anim` is for the user. You judge motion from the
  frames in order (`contact --guides`) and from `onion`.
- Keep thumbnails large enough to see faces and hands: 4 frames per row at `--thumb 256` or
  more. If a detail matters, crop it and look at the crop.
- Compare against the **prompt**, clause by clause, not against your memory of it.

## Every image

- [ ] Everything the prompt named is present (count the items; a requested shield was once missing).
- [ ] Nothing extra: no text, numbers, borders, signatures, watermarks, stray specks.
- [ ] Anatomy: two arms, two legs, hands with plausible fingers, one head, eyes aligned.
- [ ] Style matches `STYLE.md`: outline weight, shading, palette, view.
- [ ] Nothing cut off by the image edge.

## Transparent assets

- [ ] `hi-post info`: `alpha:native`, a sensible transparent share (a lone figure: 60–90%).
- [ ] After `hi-post alpha`: `partial` under ~3%, `hi-post check` shows `resid%` 0.
- [ ] No halo or dark fringe on the checkerboard; no half-transparent floor shadow.
- [ ] Holes that should be see-through are (between arm and body, between legs).

## Sprite frames

- [ ] `slice --expect N` succeeded; frames are in the intended order, row-major.
- [ ] One character: same face, hair, outfit, colours, proportions in every frame.
- [ ] Each frame's pose is the one its prompt sentence asked for, and neighbours differ.
- [ ] `onion`: one red feet line (no vertical jitter); head line moves only where the pose says so.
- [ ] `check`: no height flag you cannot explain by the pose; colour distance under ~0.30.
- [ ] No frame touches its cell edge; weapons and capes are not clipped.
- [ ] A loop closes: the last frame leads back into the first.
- [ ] Facing right throughout.

Typical defects and what to do:

| Seen | Do |
|---|---|
| Frames merged or split by `slice` | let `--expect N` pick the gap; if it cannot, the figures touch — regenerate with "wide empty gaps" |
| A ground line or shadow joins the figures | remove every ground word from the prompt; add "no ground, no floor line, no shadows" |
| Poses nearly identical | rewrite the frame sentences as extremes of the motion |
| One frame wrong, the rest right | inpaint that frame (`guides/consistency.md`, mechanism 2) |
| The character itself is off | new seed; the whole sheet is one draw |
| Size drifts between frames of one row | it was drawn that way: regenerate, or accept and say so. Do not hide it with `--scale each` |

## Animation (from `animate`)

Look at each chosen candidate's `overlay.png` (magenta = the guide) and the final contact sheet.

- [ ] **Facing**: every frame faces the direction asked. A back view drawn for a front view
  passes the silhouette scores; the `facing` check and your eyes catch it.
- [ ] **Legs alternate**: the two contact frames show opposite legs leading; passing and flight
  frames are different from both.
- [ ] Each frame sits inside its guide outline; no frame is a copy of its neighbour
  (`motion_ratio` near 1).
- [ ] The body rises and falls across the cycle; the head stays roughly in place sideways.
- [ ] Held items are present in every frame and in the same hand; note any that flicker.
- [ ] Face, hair and outfit are the same drawing across frames, not just the same colours.
- [ ] The loop closes: the last frame leads into the first.
- [ ] Mirrored directions: say in the report that handedness is swapped.
- [ ] Frames marked FAILED by `hi-anim` are listed in the report with their scores.

You have not seen it move. Say so, and point the user at the preview.

## Concept art and scenes

- [ ] The focal subject reads at thumbnail size.
- [ ] The camera fits the game (side-scroller: horizon level, clear walkable band).
- [ ] Scale cue present where asked.
- [ ] For a 2K final made from a pick: same composition as the pick (`--init`, not a re-roll).

## Sketches and model sheets

- [ ] Views are of the **same** design (belt, armour plates, hair agree between front/side/back).
- [ ] Same height across views; feet and shoulders line up.
- [ ] Labels spelled exactly as quoted.
- [ ] Line art really is uncoloured / unshaded when asked.

## Tiles and textures

- [ ] Look at the 2×2 preview **at the joins**: no cut shapes, no line, no brightness step.
  `hi-post tile` only reports hard seams; a "no hard seam" verdict is not "seamless".
- [ ] No vignette, no light gradient across the tile, no single eye-catching feature that will
  repeat visibly.
- [ ] Tile sets: every tile the same scale and light direction.

## Icons

- [ ] `slice --expect N`; each icon is the named item, in the named order.
- [ ] Similar visual weight; readable at the size the game shows them (shrink a contact sheet
  with `--thumb 64` and look again).

## Pixel art (after `pixelize`)

- [ ] Review with `contact --pixel` so it is enlarged without smoothing.
- [ ] The face and silhouette still read. If they do not, the source was too detailed or the
  cell too small: change the source style or the cell, not the palette.
- [ ] `palette.hex` has the intended number of colours; all frames share it.

## Reporting

For each asset: path, seed, size, model (from the sidecar), what was checked, what is wrong or
unverified. Rejected candidates: one line each with the reason. Never round "mostly fine" up to
"done".

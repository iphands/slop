# style — write the project's art rules once

`hi-gen` / `hi-post` below mean `$SKILL_DIR/bin/hi-gen` / `$SKILL_DIR/bin/hi-post`.

Output: `STYLE.md` in the project's asset root (default `assets/gen/STYLE.md`), from
`$SKILL_DIR/templates/STYLE.md`. Every other verb pastes its **style clause** verbatim.

## Steps

1. **Find what already exists.** Look for an asset directory, existing art, a design doc, a
   README section on look and feel, the engine and its target resolution. If the project has
   art, describe *that* look; the new assets must sit beside it.
2. **Ask only what you cannot infer**, at most once: camera (side / top-down / isometric),
   painted vs cel-shaded vs pixel art, and the size sprites are shown at. If the user said
   "just pick", pick and write the choice down as yours.
3. **Draft 3–4 candidate style clauses** — one sentence each, naming rendering, outline, colour
   and light. Read `$SKILL_DIR/guides/prompting.md` ("Style clauses").
4. **Probe each on the same subject**, same seed, so only the style differs:

   ```bash
   hi-gen batch work/style_jobs.json        # template + vars: see templates/jobs.example.json
   hi-post contact assets/gen/style/raw -o assets/gen/style/work/contact.png --thumb 512
   ```

   Use a subject from the game (its hero, a typical prop). Open the contact sheet.
5. **Show the user the sheet** and say which you would choose and why. Wait for the choice
   unless they delegated it.
6. **Write `STYLE.md`**: the chosen clause exactly as generated, the camera sentence, exclusions,
   sizes, and — for pixel art — the palette (`hi-post palette PICK.png -o assets/gen/STYLE.hex`).
7. Record the probe seeds and the rejected clauses in `STYLE.md` under "History", one line each.

## Rules

- The style clause is **frozen text**. Changing a word later changes every future asset; if it
  must change, add a dated line to History and say which assets predate it.
- Keep it short (under ~30 words). Long clauses crowd out the subject.
- Do not name artists or existing games.
- A style is proven by more than one subject: before finishing, run the chosen clause on a
  second, different subject (a prop if the first was a character) and look.

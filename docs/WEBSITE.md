# Website

The marketing site of Frost Client, in `website/`: a home page (`index.html`) and the benchmark report (`benchmarks.html`). Static files, no server, no
tracking, nothing loaded from other hosts. Decision: ADR-0066.

| Task | Command, in `website/` |
|---|---|
| Install, write with live reload | `npm ci`, `npm run dev` |
| Build into `dist/` | `npm run build` |
| Check the numbers against the published report | `npm test` |
| Use the built site in Chrome, pictures in `shots/` | `npm run build`, then `npm run check` |

`dist/` works in any folder of any static host. It is not hosted anywhere yet.

## Where things come from

- **Numbers:** `src/data.ts` computes them from the files behind `docs/native/FROST_BENCHMARKS.md`: `frost-own-runs.json` (newest: Horizon, Frost with both servers), `frost-light-runs.json` (before and
  after) and `frost-runs.json` (26 December, all five programs). Each is a `Series`; programs of different series never share a chart. `npm test`
  fails if site and report differ, if a chart names the wrong winner, or if the recorded frames do not belong to the runs.
- **Every frame:** `public/frames.json` (80 flights) and `frames-newest.json` (48; JSON, because the preview does not give `.bin` files to public visitors), made by `scripts/frames.mjs` from the raw output of `bench.py` (on the owner's PC in `.worktrees/n01/final2` and
  `own-runs`).
- **Roadmap:** written by hand from `docs/native/FEATURES.md`. No dates.
- **Landscapes and logo:** the launcher's own code (`launcher/src/art`), imported, not copied. A change there changes the site.
- **Modules:** names and descriptions in `src/hud.ts` are copied by hand from `engine/client/src/modules.rs`.
- **Screenshots:** real ones, cropped by `scripts/images.mjs` from test pictures on the owner's PC. They show Minecraft, and one shows names and icons of projects on Modrinth.

## After a new benchmark

Point `NEWEST` in `src/data.ts` at the new file, run `node scripts/frames.mjs NEWEST <folder>`, `npm test`, and read the sentences: ratios, notes in `src/data.ts` and the text of both pages are written by hand.
The test covers the averages, the winners and the counts of long frames, not every ratio.

## Rules for the text

- Say where Frost loses, next to where it wins. No claim about a client that was not measured (Lunar, Badlion).
- No download, licence, date, user number or quote that does not exist.
- When something in `docs/native/FEATURES.md` changes state, change "What works today" and the roadmap.
- The page is the link in the form for Mojang's review (2026-12-28). It says that a game needs an account that owns Minecraft, that offline play comes only after that check, and that Mojang has not approved Frost yet (ADR-0064).

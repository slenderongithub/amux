# niti desktop (Rust)

The desktop app for niti, rewritten natively in Rust on [GPUI](https://gpui.rs) (Zed's GPU UI
framework, as the `gpui-pre` snapshot) with [gpui-component](https://gpui-kit.com) for text input
and Markdown. It replaces the Electron app in `../niti-app/`. Both live side by side until this one
does everything the Electron app does; then `niti-app/` goes, and the files the phone imports
from it move here.

It runs the same engine as the terminal app (`niti-core serve`) and shares its config, keys,
trust list and sessions, exactly like the Electron app: same handshake, same routes, same event
stream. How the whole repo fits together: `../project_context.md`.

## The look

A new design language, "paper & ink", from the owner's lisn references
(`~/Downloads/lisn design ideas`, lisn's `docs/DESIGN.md`):

- Soft off-white (or near-black) grounds, white (or charcoal) cards with very round corners and
  wide, neutral, low-opacity shadows. No glow: hover and selection are a fill or a crisp ring.
- One signature: a grainy orange → coral → pink → violet gradient (`assets/textures/`) with a
  glossy top, on the one thing that matters (send, a primary action, progress).
- Pastel status chips with a same-hue lucide icon; dot-matrix meters; big bold numerals.
- Inter and JetBrains Mono (vendored, OFL). Every colour is a token in `src/ui/theme.rs`, in
  light and dark.
- Springs on everything spatial (GPUI's `with_spring`, keyed so velocity carries across
  changes): the rail's page tile, segmented controls, switches, cards arriving, progress.
  Reduce Motion (Settings) settles them at once.

## Features

- **Open a folder:** recents, drop a folder on the window, a trust prompt, a clear error with the
  core's log when it won't start.
- **Session:** the team down the left (avatar, role, model, state, what each agent is doing, its
  context), every transcript side by side or one focused. Streaming Markdown, live tool calls
  with their output, read/search runs grouped ("Read 3 files"), shell cards, diffs with line
  numbers and word-level highlights, the checklist pinned on top, niti's checks on local agents'
  work, and the run summary with next steps.
- **Composer:** a floating pill. Build/Plan, who it goes to (the team, niti picks, everyone
  working, one agent), Interrupt now, `/commands`, `!shell`, Stop. A live goal turns text into
  a note for its next round.
- **Approvals:** cards above the composer with the diff or command, a countdown to the core's
  own deny, Allow, Always for this agent, Deny, Deny and say why, Allow all (never the
  dangerous ones).
- **Overview:** run progress as a dot grid, tokens, cost, files; the team as live cards; the
  agents' conversation; changed files.
- **Tasks:** a board by status, with hand-offs and reassigning.
- **Usage:** per agent, rate limits, all-time history as a 26-week dot heatmap, per model.
- **Files:** the project's files with changed ones marked; a viewer with the agents' changed
  lines highlighted and write locks shown.
- **Models:** this Mac, downloads in flight, installed models with niti's check, unload, check
  again.
- **Settings:** appearance, Reduce Motion, auto-approve, thinking, compaction, project
  instructions, the team, provider keys, integrations, restart the core.
- **Keys:** ⌘1–⌘6 pages, ⌘, settings, ⌘L composer, ⇧⇥ Build/Plan, ⌘. stop, ⇧⌘L light/dark,
  ⌘W close the project.

Not here yet (the Electron app still has them): the team builder and key entry in setup, the
models catalogue and downloads, the import graph, editing files, the command palette, and
packaging.

## Run

```sh
cd niti-desktop
cargo run                 # dev: runs the engine from ../src via bun
cargo run -- ~/code/app   # straight into a project
```

### Known problem: linker "unknown architecture arm64e.x1"

The Command Line Tools are older than the newest macOS SDK beside them. Update the tools, or
build against an older SDK:

```sh
export SDKROOT=/Library/Developer/CommandLineTools/SDKs/MacOSX26.5.sdk
```

The Metal shaders compile at runtime (`runtime_shaders`), since the Command Line Tools have no
`metal` compiler.

## Check

```sh
cargo test --lib                    # reducer, humanize, diff, format, SSE, wire types
cargo test --test live              # client + reducer vs a real niti-core and the scripted model
cargo build && bun scripts/smoke.ts # the real app: a run with approvals, every page in both themes
cargo clippy --all-targets
```

The live and smoke checks use the repo's scripted model (`scripts/e2e/fakellm.ts`) and the
Electron app's fixture (`scripts/fixture.ts` reuses it), with the isolation env, plus
`NITI_DESKTOP_PREFS` for this app's own recents. No network, no cost, none of your state.

## Layout

```
src/core/    niti-core: process + handshake + trust (process.rs), routes (api.rs),
             the event stream (sse.rs), wire types (types.rs)
src/state/   the session reducer and its helpers, ported from niti-app's lib/
src/ui/      theme (tokens), kit (components, motion), app (launch → workspace),
             workspace (shell, actions), session, pages, assets
assets/      fonts, lucide icons, avatars, grain textures (embedded by build.rs)
scripts/     fixture.ts, smoke.ts
tests/       live.rs
```

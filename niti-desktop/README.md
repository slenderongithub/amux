# niti desktop (Rust)

The desktop app for niti, rewritten natively in Rust on [GPUI](https://gpui.rs) (Zed's GPU UI
framework, as the `gpui-pre` snapshot) with [gpui-component](https://gpui-kit.com) for text input
and Markdown. It replaced the Electron app (`niti-app/`, retired in November 2026); the phone took
the code it shared with that app.

It runs the same engine as the terminal app (`niti-core serve`) and shares its config, keys,
trust list and sessions: same handshake, same routes, same event stream. How the whole repo fits together: `../project_context.md`.

## The look

Its own design language (the owner's revamp, November 2026), not the Electron app's. A tinted
rail runs the window's full height (Collapse ⌘B, Search ⌘K, the pages with live counts,
the team, this session's spend) and collapses to an icon column with dark tooltips; each page
sits in a raised panel set into it, and a page with panes of its own (the session's files,
settings' sections) shows them as separate rounded panels with a gap between, never a hairline. The project is the first step of the title bar's breadcrumb
(project › page), centred in the bar, and opens the project's menu. niti's accent is light blue by
default, with twelve other pastels round the colour wheel to pick in Settings → Appearance (Iris
to Aqua): the current page, the chosen tab and the chosen quantization are the accent's fill with dark
ink, and the project graph's folders wear a scheme of the accent's own (`theme.rs graph_palette`: its
hue first, eight hues 45° apart, each 3:1 on the canvas). Plan mode is yellow. A quantization's fit is a green, yellow or red label cut into its card's
lower-right corner. Corners are soft and large (10–20px). Pages are minimal: a title and no
subtitle, lists and tables over decorated cards, nothing shown twice, 14px Inter with JetBrains
Mono for data. Labels are text on a solid tint (no icons, dots or outlines); primary buttons are
ink (black or white). The welcome, trust and team-setup screens are a small window; opening a
project grows it to the workspace. Colour goes to data: agents,
stacked token bars, the context windows as dot grids, task progress. Tokens in
`src/ui/theme.rs` (light and dark), components in `src/ui/kit.rs`; no gradients, no glow.
Icons are [Solar](https://github.com/480-Design/Solar-Icon-Set) Bold (CC BY 4.0,
`assets/icons/LICENSE.txt`), referred to by meaning (`icon("trash", …)`), so swapping a glyph is
one file; each SVG's viewBox is cropped to its glyph (at most 2 units a side) so they read at
full size. niti's logo is its web, white on ink and anchored in the tile's lower-left corner
(`assets/brand/logo.svg`, the repo's `assets/logo.svg`): beside the name on the welcome, starting and
about screens, and on the Dock (`brand/dock.png`, set at launch since the app runs unbundled). Models
wear their family's mark: two letters on a solid tint in the family's colour, never a maker's logo.

Springs on everything spatial (GPUI's `with_spring`, keyed so velocity carries across changes):
the rail's width and its fading labels, the active page tile, segmented controls, bars growing in.
Reduce Motion (Settings) settles them at once.

## Features

Everything the retired Electron app did, page for page:

- **Open a folder:** recents, a trust prompt, a clear error with the core's log when it won't
  start; the team builder (providers, keys, local models, roles) on first run and from
  Settings → Team.
- **Session:** the team rail, transcripts side by side or one focused, streaming Markdown, tool
  calls, grouped reads, shell cards, diffs with word-level highlights, checks, the run summary;
  the composer with Build/Plan, targets, `/commands`, `@files` and `!shell`; files open as
  editor tabs (syntax highlighting, save with conflict checks, write locks).
- **Approvals:** the diff or command, edit or tell before allowing, a countdown, Allow all.
- **Tasks:** the board and the dependency graph, a sheet per task with reassigning.
- **Tokens:** this session (per agent, context windows, rate limits, runs) and all time
  (heatmap, 90-day chart, per model).
- **Graph:** the project's import graph or the team's message graph, on the Electron app's engine
  ported exactly (`state/physics.rs`: Barnes–Hut, collisions, a 60Hz step that freezes when
  still): eased camera, zoom to the cursor, flick to pan, drag to pin, search, hover and
  selection cards, a minimap, the layout sliders, message pulses.
- **Dashboard:** run tiles, the agents' conversations threaded by pair, agents, changed files,
  tasks, an inspector per agent with a mid-task message.
- **Models:** recommended for this Mac, the whole Hugging Face catalogue with filters, a sheet
  per model (quantizations and their fit, niti's check, the model card), installed models,
  downloads, models found from other apps, the MLX engine.
- **Settings:** appearance, team, provider keys, web search, agent behaviour, integrations,
  worktree, history, about.
- **Everywhere:** the ⌘K palette, the model picker, the shortcuts sheet (F1), notifications and
  the dock badge.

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
cargo build && bun scripts/smoke.ts # the real app checks itself: 61 named checks (see src/ui/harness.rs)
cargo clippy --all-targets
bun scripts/tour.ts /tmp/niti-tour  # the same walk, photographing every page, sheet and section
                                    # (brings the window forward per shot: covered windows don't redraw)
bun scripts/demo.ts [out]           # promo pictures and recordings: six agents of placeholder work
bun scripts/demo.ts [out] --photos  # the same pictures, without the recordings
bun scripts/demo.ts --live           # the filled app, still moving, to use and record by hand
```

The live and smoke checks use the repo's scripted model (`scripts/e2e/fakellm.ts`) and this app's
fixture (`scripts/fixture.ts`, which holds the isolation env beside `scripts/e2e/*`), plus
`NITI_DESKTOP_PREFS` for this app's own recents. No network, no cost, none of your state.

## Layout

```
src/core/    niti-core: process + handshake + trust (process.rs), routes (api.rs),
             the event stream (sse.rs), wire types (types.rs)
src/state/   the session reducer and its helpers, ported from the Electron app's lib/
src/ui/      theme (tokens), kit (components, motion), app (launch → trust → setup →
             workspace), workspace + shell, one file per page and overlay, harness (the
             app driving itself for smoke and tour)
assets/      fonts, Solar icons, avatars (embedded by build.rs)
scripts/     fixture.ts (a throwaway project on the scripted model, with the test isolation env),
             smoke.ts, tour.ts, demo.ts (+ winid.c, the window finder they build)
tests/       live.rs
```

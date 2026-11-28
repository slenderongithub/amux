# niti: one engine, four products — keep them uniform

niti ships **one product in two packagings**, plus **two companions** that control it remotely, all
from this repository:

| Product | Lives in | What it is | README |
|---|---|---|---|
| **CLI** (the main product) | `src/`, `tui/`, `web/`, `scripts/`, `bin/` | `niti` (Go TUI) + `niti-core` (Bun engine) + the web dashboard. | `tui/README.md` |
| **Desktop app** | `niti-desktop/` | The same product as a desktop app over the same engine: Rust on GPUI, with its own design language. | `niti-desktop/README.md` |
| **Relay** (companion) | `niti-relay/` | Cloudflare Worker + Durable Objects (or Bun): devices register under an email (only a name), forwards end-to-end encrypted frames between a Mac's core and a phone, sends pushes. Never sees content. | `niti-relay/README.md` |
| **Mobile app** (companion) | `niti-mobile/` | Expo, iOS-first remote control for a running core: watch, steer, approve, pause. All work still runs on the Mac. | `niti-mobile/README.md` |

Shared code is imported, never copied:

- `src/` is `niti-core`, the engine the CLI and the desktop app **both** run (the app runs it as
  `niti-core serve`).
- `src/remote/protocol.ts` is the wire protocol the core, the relay and the phone share.

(The archived v1 Ink TUI in `old-tech/`, a VS Code fork in `ide/` and an earlier Electron app in
`desktop/` were deleted in October 2026. The Electron + React desktop app in `niti-app/` was retired
in November 2026 for `niti-desktop/`; the phone took the reducer and avatars it imported from it, into
`niti-mobile/src/shared/` and `niti-mobile/assets/avatars/`. None of them exists in the repo.)

# The docs

| File | Is | Update it when |
|---|---|---|
| `README.md` | The GitHub page, for users. | **Only when the user asks.** Don't edit it as a side effect of other work. |
| `project_context.md` | The universal README: the whole repo's architecture, engine, API, data, remote control, testing, releasing and history. | Anything structural changes: a new module, route, event, command, option, file on disk, product, or security property. |
| `tui/README.md`, `niti-desktop/README.md`, `niti-mobile/README.md`, `niti-relay/README.md` | Each product's own README: what it does, how to run and check it, its layout. | That product's features, keys, commands, run or check steps change. |
| `CLAUDE.md` (this) | The rules. | A rule changes or a new one is learned. |

A doc change belongs in the same commit as the change it describes. `README.md`,
`project_context.md` and `CLAUDE.md` count as the CLI for the commit rule below.

# Rules, in order of how easy they are to break by accident

1. **Never put changes to two products in one commit.** A mirrored change is two commits; the relay
   and the mobile app get their own commits too. Commit by explicit path: never `git add -A` at the
   repo root. If a file you need to edit already has uncommitted changes from another product, say
   so and ask; don't sweep them in. Check `git status` before you start, not after. Branch first
   when on `main`.
2. **Keep the CLI and the desktop app uniform.** They are the same product bundled differently, so a
   change on one side gets its matching change on the other. Fix or extend the engine itself rather
   than working around it in a client. Logic the app ported from the CLI moves in step with it: the
   graph physics in `web/graph.js` ⇄ `niti-desktop/src/state/physics.rs`, the team builder in
   `tui/internal/wizard/picker.go` ⇄ `niti-desktop/src/ui/setup.rs`, the test isolation env in
   `scripts/e2e/*` ⇄ `niti-desktop/scripts/fixture.ts`. Intentional differences stay (the app's own
   version line, its native features, each product's design tokens).
3. **Keep the phone in step with the desktop app.** It folds a session's events with its own copy of
   the reducer (`niti-mobile/src/shared/`, the Electron app's, which `niti-desktop/src/state/` ports):
   a change to how one reads events gets its matching change on the other. It still wears the Electron
   app's design language (tokens, Inter + JetBrains Mono, the shadcn variants, avatars, rail and
   transcript rows) and moves to the Rust app's look in a later pass. A change to
   `src/remote/protocol.ts` is a change to the phone (and the relay): run their checks too.
4. **Never let one product's files into another's view of the project.** `niti-app`, `niti-desktop`,
   `niti-relay` and `niti-mobile` are in the `IGNORE` set in `src/graph/filegraph.ts`, which bounds the `/graph` view
   and the project map in every agent's system prompt. Any other filter that lists project files
   must honour that set; `filegraph.test.ts` asserts it, so if you are about to make that test pass
   by editing the test, you have it backwards. IGNORE matches any path segment: only add names a
   user's own project won't use (`niti-app`, not `app`).
5. **Test cores never touch real state.** Every harness sets the isolation env (`NITI_AUTH_FILE`,
   `NITI_TRUST_FILE`, `NITI_REMOTE_FILE`, …) so a test never reads your keys or dials a real relay.
   A new harness, or a new file under `~/.config/niti/`, gets its env var in `scripts/e2e/*` and
   `niti-desktop/scripts/fixture.ts` both.
6. **Remote control's security holds.** Phones reach the core only through the bridge's route and
   command **allowlists** (`src/remote/bridge.ts`): add to them deliberately, never to anything that
   touches keys, auto-approve, settings, the team, `/remote` or allowing devices. Pairing stays a
   code typed on the phone and checked by CPace (`protocol.ts` `Pake`): the code never crosses the
   relay, every try counts against it, registering is signed by the device's key, and the phone opens
   only Macs it pinned when pairing. The relay forwards nothing but the pairing exchange between a Mac
   and a phone it hasn't allowed; pushes carry no code or commands. A protocol change bumps `PROTOCOL`.
7. **Measure agent-loop changes.** Before and after any change to the agent loop, its prompts or its
   tools, run `bun run scripts/eval/run.ts --repeat 3` and compare.
8. **Big trees.** `niti-desktop/target` holds the Rust builds (several GB); `niti-mobile/` and
   `niti-relay/` have their own `node_modules`. Never point a directory walk at the
   repo root without a boundary.
9. **Commit messages carry no AI attribution** (no `Co-Authored-By: Claude` or similar).
10. **Release by the book** (`project_context.md` → Releasing). The CLI (`v*`, npm) and the app
    (`app-v*`) have their own version lines; never bump one to match the other. The app has no DMG
    while the Rust app is unpackaged (the last, `app-v0.1.3`, was the Electron app's). npm is published
    by hand: the five platform packages first, the root `@slenderbuilds/niti` last, only once all five
    are on the registry.

# UI & design system rules

For the **desktop app (`niti-desktop/`), the web dashboard and the mobile app (`niti-mobile/`)**. The
CLI's UI is a Go/Bubbletea terminal app (`tui/`) with none of this in it.

- **Rule 0:** Any UI design work uses `ui-ux-pro-max` for direction, and the shadcn MCP for the
  phone's components.
- **The desktop app (`niti-desktop/`)** has its own design language (decided by the owner, November
  2026): its tokens live in `src/ui/theme.rs` (light and dark), its components in `src/ui/kit.rs`, its
  icons are Solar Bold (`assets/icons`). Components never hold raw colours: a new colour is a token in
  `theme.rs`, in both appearances. No gradients.
- **Rule 3 (phone):** keep compound structures: a Card is `CardHeader` / `CardTitle` / `CardContent`,
  not arbitrary containers (`src/components/ui.tsx`, the shadcn variants as React Native parts).
- **Rule 4 (phone):** semantic tokens only, never raw hex in components: `niti-mobile/src/lib/colors.ts`
  (the Electron app's graphite palettes, until the phone moves to the desktop's look). A new colour
  lands there as a token, light and dark, with its reason.
- **Rule 5 (phone):** icons are lucide only (`lucide-react-native`).
- **Rule 6 (phone):** every control reaches 44pt, motion stops under Reduce Motion, type runs two
  points above the desktop's; otherwise it matches the desktop.
- **Rule 7 (phone):** no Liquid Glass. iOS draws its title bar, `Alert`, `ActionSheetIOS`, part-height
  sheets and `Switch` in it, ignoring niti's colours; use the app's own `Header`, `alert()`
  (`src/components/dialog.tsx`), `Switch` and full page sheets.

# Checking

| What | Command |
|---|---|
| Engine and dashboard | `bun test ./src ./web` · `bun run typecheck` |
| The whole CLI end to end (core, remote path, CLI, TUI, real terminal, relay) | `zsh scripts/e2e/run.sh` |
| Go TUI | `cd tui && go build ./... && go vet ./... && go test ./...` |
| Desktop app | `cd niti-desktop && cargo test --lib && cargo test --test live && cargo build && bun scripts/smoke.ts && cargo clippy --all-targets` |
| Relay | `cd niti-relay && bun test && bunx tsc --noEmit` |
| Mobile | `cd niti-mobile && npm run typecheck && bun test ./src && npx expo export --platform ios` |
| Agent quality | `bun run scripts/eval/run.ts --repeat 3` |

All of it runs against the repo's scripted model (`scripts/e2e/fakellm.ts`): no network, no cost.
Verify both sides of a mirrored change. The user does visual verification of the apps; don't
screenshot them to check.

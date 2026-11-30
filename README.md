<p align="center">
  <img src="assets/logo.png" width="104" alt="niti">
</p>

<h1 align="center">niti</h1>

<p align="center">
  <strong>A team of AI coding agents, working on one project.</strong><br>
  A native desktop app, written in Rust, for macOS. And the same team in your terminal.
</p>

<p align="center">
  <a href="#install"><b>Install</b></a>
  &nbsp;·&nbsp;
  <a href="#features">Features</a>
  &nbsp;·&nbsp;
  <a href="#screens">Screens</a>
  &nbsp;·&nbsp;
  <a href="#safety">Safety</a>
  &nbsp;·&nbsp;
  <a href="#the-terminal">The terminal</a>
</p>

<br>

<p align="center">
  <img src="assets/session.png" alt="niti's session: six agents working on one goal side by side, the team in the rail and the project's files beside them" width="920">
</p>

<br>

## What it is

niti runs a team of up to six coding agents on one project, each on the model you choose. Ask for what you want. One agent leads: it turns the request into a plan, the others build their parts at the same time, and they ask each other questions as they go. You watch every edit, command and message as it happens, approve what matters, and step in whenever you like.

<p align="center">
  <img src="assets/agent.png" alt="One agent's transcript: its checklist, the files it read and the diff it wrote" width="760">
</p>

## Features

- **A team, not a chatbot.** Mix models by strength: a careful one to plan, a fast one to build, a cheap one to review. Independent tasks run at the same time.
- **The models people use.** The ten most used providers: Anthropic, OpenAI, Google Gemini, OpenRouter (one key for every other model), DeepSeek, Qwen, Mistral, xAI, Kimi and GLM, each spoken to in its own dialect: OpenAI and Grok on their Responses API, reasoning levels each one accepts, prompt caching where it pays. Plus any OpenAI-compatible endpoint, and models that run on your Mac.
- **Local models, done properly.** niti recommends the models that fit your Mac's memory, downloads them from Hugging Face, and runs them on llama.cpp or Apple's MLX. Each model's context is sized from its own architecture, so a 12B model gets 32k on a 16 GB Mac, not 8k. Small models get a harness built for them (one step at a time, their work checked and sent back); big ones get out of the way. Models that don't fit in memory together take turns. Models you already have in other apps show up too.
- **Watch it work.** Every edit is a diff, every command streams its output, every agent keeps its checklist in view. Each run ends with a summary of what changed and what it cost.
- **Checked before "done".** An agent's work has to pass your project's own build or type check, and code that won't load (a broken import, a name read before it exists) is flagged the moment it's written. A local model's work is checked by niti itself: tests that passed before it started must still pass, and niti starts the server, asks it the routes the task named, and sends back what's wrong.
- **You stay in charge.** Approve writes and commands with the diff in front of you, edit them first, or tell the agent what to do instead. Plan first and run only when you like the plan. Undo any write.
- **The whole picture.** A task board with its dependency graph, a live graph of who is talking to whom, your project's import graph, and every token counted, this session and all time.
- **Built to feel good.** GPU-drawn, with springs on everything that moves, light and dark made by hand, and thirteen pastel accents to choose from.

## Screens

<table>
  <tr>
    <td width="50%"><img src="assets/team-graph.png" alt="The team graph"><br><sub><b>The team</b>, talking to each other live</sub></td>
    <td width="50%"><img src="assets/tasks.png" alt="Tasks and their dependencies"><br><sub><b>The plan</b>, as tasks and what each one waits for</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/dashboard.png" alt="The dashboard"><br><sub><b>The dashboard</b>: the run, every agent, every changed file</sub></td>
    <td width="50%"><img src="assets/tokens.png" alt="Tokens, all time"><br><sub><b>Tokens</b>, this session and your whole year</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/models.png" alt="A model's page"><br><sub><b>Models</b> that fit your Mac, with how well they'll run</sub></td>
    <td width="50%"><img src="assets/project-graph.png" alt="The project graph"><br><sub><b>Your project</b>, mapped by what imports what</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/appearance.png" alt="Appearance settings"><br><sub><b>Thirteen accents</b>, light, dark or the system's</sub></td>
    <td width="50%"><img src="assets/light.png" alt="Light mode"><br><sub><b>Light and dark</b>, both made by hand</sub></td>
  </tr>
</table>

## Install

**The desktop app** (Apple Silicon, built from source for now; a download is coming)

You need [Rust](https://rustup.rs) 1.88 or later and [Bun](https://bun.sh) 1.3 or later.

```sh
git clone https://github.com/slenderongithub/niti && cd niti
bun install
cd niti-desktop && cargo run --release
```

niti opens to a small window. Pick a project folder, trust it, and build your team: for each teammate, a provider, a model, a name and a one-line job. Add your API keys in the same place, or pick local models and skip keys entirely.

**The terminal app** (macOS, Linux and Windows)

```sh
npm install -g @slenderbuilds/niti
niti
```

Prebuilt, so there's nothing else to install. Both apps share your keys, teams and sessions.

## How it works

1. **Ask.** Say what you want built or fixed. A greeting gets a reply and a question gets an answer; only a request to change something becomes a plan.
2. **Plan.** The lead splits the work into tasks with dependencies and gives each teammate their part. Independent tasks start at once.
3. **Build.** Agents write, run and check their work, and ask each other when they need to. You approve what's risky, steer by typing, and stop them with <kbd>esc</kbd>.
4. **Review.** Every run ends with what changed, what it cost and a suggested next step. Follow-ups adjust the unfinished plan instead of starting over.

## Under the hood

- **Rust, natively.** The desktop app is drawn on the GPU with [GPUI](https://gpui.rs), Zed's UI framework. No web view, no Electron.
- **One engine.** Both apps drive `niti-core`, a TypeScript engine on Bun, over local HTTP and server-sent events. The terminal app is Go and [Bubble Tea](https://github.com/charmbracelet/bubbletea).
- **Plans as a graph.** Tasks carry dependencies and hand-offs, and run concurrently where they can. The lead reviews the result at the end.
- **Starts oriented.** A map of the repository rides in every agent's prompt, so work begins with context instead of guesses.
- **Honest about cost.** Prompt caching tuned per provider, real context windows and prices per model, and thinking tokens counted.
- **Picks up where you left off.** Every turn is saved. Unfinished work resumes, and `/rewind` reverts the last file writes.
- **Extensible.** MCP servers and language servers join the same tool loop, behind the same approvals.

The full architecture record lives in [`project_context.md`](./project_context.md).

## Safety

- Your **keys** stay on your machine, in `~/.config/niti/auth.json` (readable only by you) and your system keychain.
- **Shell commands** run in the operating system's sandbox (Seatbelt on macOS, bubblewrap on Linux). They can write only inside the project and can't read your SSH or cloud keys.
- **Credential files** like `.env` and private keys can't be read by an agent without asking you.
- **Risky actions ask first**, with the exact diff or command shown. Dangerous commands always ask, even with auto-approve on.
- **A team on local models** runs entirely on your Mac. Nothing you write leaves it.
- **Remote control** from the companion iPhone app (`niti-mobile/`) is end-to-end encrypted. The relay between your Mac and your phone never sees what's sent, and a phone gets in only with a code you type on it.

## The terminal

The same team in a terminal UI. <kbd>^p</kbd> opens the command palette, <kbd>⇧tab</kbd> switches between Build and Plan, <kbd>/</kbd> lists every command, and <kbd>f1</kbd> explains every key. `/dashboard` opens a live view in your browser. Six themes, each with a light version.

## Configure

The team lives in `.niti/agents.yaml` in your project. The apps rewrite only its `agents:` block; everything else is yours to edit.

```yaml
agents:
  - id: architect
    provider: anthropic
    model: claude-opus-5
    role: Architect
    lead: true
  - id: engineer
    provider: local
    model: unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF:Q4_K_M
    role: Backend Engineer

permissions:
  shell: { "git *": allow, "git commit *": ask, "rm -rf*": deny }

auto: false   # true: approve anything not explicitly denied
```

## Status

The terminal app is on npm, at **0.4.9**. The desktop app is new, at **0.1**: it's built from source for now, and a signed download is coming. Please [open an issue](https://github.com/slenderongithub/niti/issues) if anything misbehaves, and include `.niti/core.log` from your project.

## Credits

niti stands on work by others, used under their licenses.

| | |
|---|---|
| [GPUI](https://gpui.rs) and [gpui-component](https://github.com/longbridge/gpui-kit) | Desktop UI framework (Apache 2.0) |
| [Bubble Tea](https://github.com/charmbracelet/bubbletea) | Terminal UI framework (MIT) |
| [llama.cpp](https://github.com/ggml-org/llama.cpp) and [mlx-lm](https://github.com/ml-explore/mlx-lm) | Run local models (MIT) |
| [Inter](https://rsms.me/inter/) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/) | Type (SIL OFL 1.1) |
| [Solar icons](https://www.figma.com/community/file/1166831539721848736) by 480 Design | Interface icons (CC BY 4.0) |

<br>

<p align="center">
  <sub>Made by <a href="https://github.com/slenderongithub">@slenderongithub</a>. niti is MIT licensed.</sub>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/public/logo.svg">
    <img src="site/public/logo-light.svg" width="72" height="72" alt="Localix CLI">
  </picture>
</p>

<h1 align="center">Localix CLI</h1>

<p align="center">
  <strong>A lightweight, high-performance coding agent for your terminal, editor and CI</strong>
</p>

<p align="center">
  One Rust binary under 4 MB: ready to type in 17 ms, 24 MB at rest, about 1 MB for each more agent. Run many agents at once on the machine you have, sandboxed by default, and put the same binary in a CI job or a pod to review pull and merge requests and answer in the thread. Use a ChatGPT sign-in, OpenRouter, your own key or a local model.
</p>

<p align="center">
  <a href="https://github.com/localixai/localix-cli/actions/workflows/ci.yml"><img src="https://github.com/localixai/localix-cli/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="https://github.com/localixai/localix-cli/releases/latest"><img src="https://img.shields.io/github/v/release/localixai/localix-cli?color=black&label=release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-black" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/macOS%20%C2%B7%20Linux-black" alt="macOS and Linux">
  <a href="https://buymeacoffee.com/localix"><img src="https://img.shields.io/badge/Buy%20us%20a%20coffee-black?logo=buymeacoffee&logoColor=white" alt="Buy us a coffee"></a>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#measured">Measured</a> ·
  <a href="#many-agents-at-once">Many agents</a> ·
  <a href="#in-ci-and-code-review">In CI</a> ·
  <a href="#at-your-terminal">At your terminal</a> ·
  <a href="#in-your-editor">In your editor</a> ·
  <a href="#documentation">Docs</a> ·
  <a href="https://cli.localix.ai">cli.localix.ai</a>
</p>

<p align="center">
  <a href="https://cli.localix.ai">
    <img src="docs/assets/demo.gif" alt="llx at a terminal, every step a real run: /model shows the providers signed in to (OpenAI, Anthropic, Google, OpenRouter, DeepSeek, Moonshot AI, Z.AI) and Claude Haiku 5.5 is picked; its thought shows above an answer that streams in with a cluster planner, its slider and switch worked from the keyboard and its button sending the plan back; a failing test is fixed, answers are drawn with steps, tabs, a table and a formula, two agents work in parallel" width="880">
  </a>
</p>

<p align="center">
  <sub>Every step a real run: any provider and model · a fix · answers · agents · a decision · a ship check. It plays on <a href="https://cli.localix.ai">cli.localix.ai</a> too, by chapter, where it can be paused and copied from.</sub>
</p>

## Quick start

**1. Install** on macOS or Linux, either way:

With the install script, into `~/.local/bin`, checked against the release's `SHA256SUMS`:

```bash
curl -fsSL https://llx.sh/install | sh
```

With npm (Node 18 or later), the same release's executable:

```bash
npm i -g @localix-ai/llx
```

To try it without installing: `npx @localix-ai/llx`.

| Installed with | Update with |
| :-- | :-- |
| the install script | `llx --update` |
| npm | `npm i -g @localix-ai/llx@latest` |

More ways (mise, cargo-binstall, cargo, a Docker image): [Installing llx](docs/install.md).

**2. Run it in your project:**

```bash
cd your-project
llx
```

**3. Sign in and ask:**

```text
/login
the median test fails, fix it
```

`/login` takes a ChatGPT sign-in, OpenRouter or a key for any of 200+ providers; a model on your own machine (Ollama, LM Studio) needs none. `llx doctor` says what is missing. A session [tells you](docs/install.md#updating) when a newer release is out.

## Why llx

llx is a model in a loop over five tools: `bash`, `apply_patch`, `ask`, `agents` and `jobs`. It reads, searches and runs your checks through the shell, and changes files with patches.

- **Fast and small.** One Rust binary under 4 MB, ready to type in 17 ms and 24 MB at rest: 4 to 167 times faster to start than the agents [measured beside it](#measured), on a fourth to a thirty-seventh of their memory. On the larger task there it finished in 60% of Claude Code's time for a ninth of the cost.
- **Many agents, one process.** Agents run in parallel as threads of the one `llx`, about 1 MB each, and start from the conversation the provider has already cached ([many agents](#many-agents-at-once)).
- **Sandboxed by default.** Commands run in the system's sandbox, which writes only inside your project (never its `.git`) and opens no network. What must reach further is asked first, for every agent alike ([modes and trust](docs/modes.md)).
- **Made for CI too.** The same binary reviews pull and merge requests, answers `@llx` in a thread and fixes what it is asked to, in GitHub Actions, GitLab CI or any container, with your key kept from the commands it runs ([in CI](#in-ci-and-code-review)).
- **Any model.** 1,000+ models from 200+ providers, and the ones on your own machine; `/model` lists every one you are signed in to ([models](MODELS.md)).
- **Answers you can read.** Code under its file's name, a diff in green and red, tables, steps and formulas, drawn in the terminal with no markup left over, and drawn as the model writes them: the first words show within a moment, not when the answer ends.
- **Saved.** Every run is a session: `llx -c` goes on with the newest one here, `llx sessions` lists them and `llx resume ID` opens one ([sessions](docs/usage.md#sessions)).

## Measured

### Start and weight

Each agent started in a terminal as you start it, ten times, with no prompt: when what you type shows on screen, the memory its start leaves running, and its files on disk. The median of ten launches on one machine (Apple M5, macOS 26), 2026-12-19; no model is called.

| Agent | Ready to type | Memory at rest | On disk |
| :-- | --: | --: | --: |
| **llx 0.10.0** | **17 ms** | **24 MB** | **3.6 MB** |
| Codex CLI 0.179.0 | 75 ms · 4.5× | 93 MB¹ · 3.9× | 385 MB · 107× |
| Claude Code 2.1.353 | 257 ms · 15× | 183 MB · 7.6× | 337 MB · 94× |
| pi 0.74.0 | 419 ms · 25× | 201 MB · 8.3× | 140 MB² · 39× |
| GitHub Copilot CLI 1.0.129 | 461 ms · 27× | 325 MB · 13× | 192 MB · 53× |
| OpenCode 1.19.5 | 2,824 ms · 167× | 885 MB · 37× | 361 MB · 100× |

<sub>¹ Plus its `app-server` daemon, already running here: 283 MB. ² Plus Node.js. "On disk" is the binary, or the npm package with its dependencies. Copilot CLI ran in a folder it trusts, where llx measured the same (15 ms, 24 MB). Gemini CLI is left out: its sign-in failed on this machine. Every run is in [benchmark/weight](benchmark/weight/README.md), and `uv run --with pyte benchmark/weight/footprint.py` repeats it with the agents on your `PATH`.</sub>

### Each more agent

With a stand-in model that has llx start agents, each running a command, `llx exec` held:

| Agents working | llx's memory | Each agent |
| --: | --: | --: |
| 0 | 9.4 MB | |
| 1 | 10.5 MB | 1.1 MB |
| 3 | 12.1 MB | 0.9 MB |
| 6 | 13.0 MB | 0.6 MB |

<sub>The stand-in's conversations are a few lines; a real agent adds what its conversation holds. `python3 benchmark/weight/agents_memory.py` repeats it, with no key.</sub>

### A task, beside Claude Code

The same task, the same model, the same Anthropic key, started in the same minute; the tests that score a run were written before it.

| Task | Model | Agent | Solved | Time | Turns | Cost |
| :-- | :-- | :-- | --: | --: | --: | --: |
| evalkit, 238&nbsp;tests | Haiku&nbsp;5.5 | **llx** | 238&nbsp;of&nbsp;238 | **286&nbsp;s** | 14 | **$0.050** |
| | | Claude&nbsp;Code&nbsp;2.1.321 | 238&nbsp;of&nbsp;238 | 478&nbsp;s | 25 | $0.46 |
| shopkit, 69&nbsp;tests | Haiku&nbsp;5.5 | **llx** | 69&nbsp;of&nbsp;69 | 69&nbsp;s | 5 | $0.012 |
| | | Claude&nbsp;Code&nbsp;2.1.321 | 69&nbsp;of&nbsp;69 | 67&nbsp;s | 4 | $0.011 |

One run of each agent, on one machine: a measurement, not a law. Every run's log, code and test output are in [benchmark/](benchmark/README.md), the slower runs too ([history](benchmark/HISTORY.md)); `bun benchmark/run.ts` repeats it on your key.

## Many agents at once

- **Agents in parallel.** Ask for parallel work and the model starts agents with its `agents` tool: each works on a thread of the one `llx`, up to six at a time, and its answer comes back to the main agent by itself. You watch them under the prompt and can stop one alone.
- **They start where the cache is.** An agent starts as a fork of the conversation as it was last sent, so it reads nothing again and its first request begins with what the provider's prompt cache already holds. Or it starts fresh, with its task alone.
- **Sessions side by side.** Up to eight sessions work in one project at once, each with agents of its own: <kbd>←</kbd> on an empty prompt lists them, and one that finishes in the background says so.
- **One set of rules.** Every agent asks the same approvals, marked with its name, and runs its commands in the same sandbox. In an editor, they show as child sessions of the thread.

[The `agents` tool](docs/tools.md#agents) · [Several sessions](docs/usage.md#several-sessions)

## In CI and code review

The same binary is a CI agent. `llx exec` gives it one task and ends with an answer, in the shape a JSON Schema defines if you pass one, and an exit code your pipeline can branch on (0 done, 1 no data, 2 out of turns, time or budget, 3 error). It works through `bash` with `gh`, `git` and your project's tools: no MCP server and no built-in prompt, so the same task runs anywhere there is a shell.

- **Where it runs.** The GitHub Action `localixai/localix-cli@v0`; the image `ghcr.io/localixai/localix-cli` (Linux x86_64 and arm64, with `git`, `jq` and `curl`) in a GitLab job, a Kubernetes pod or any container; the install script on any other runner. Starting it costs a 2 MB download and milliseconds.
- **Review every pull request.** It explores the merged tree, runs what it needs to confirm a problem, and posts inline comments with one summary it keeps up to date ([review.yml](examples/github/review.yml)).
- **`@llx` in any thread.** It answers in the thread; asked for a change, it edits the code, runs the tests and pushes to the pull request's branch, or opens a draft pull request for an issue ([llx.yml](examples/github/llx.yml)).
- **GitLab merge requests.** One job reviews the change with no write token, a second posts the note on the merge request ([GitLab](docs/ci.md#gitlab)).
- **And more.** Issue triage, a failed run explained, a pull request described, release notes, a weekly audit, a Jira item turned into a draft pull request ([examples](examples/README.md)).
- **Your key stays in llx.** It is removed from every command's variables, llx cannot be read by another process of its user on Linux, and on a hosted Linux runner the action drops `sudo` and Docker's group before llx starts. The job that posts holds no model key ([the two-job pattern](docs/ci.md#the-two-job-pattern)).

```yaml
# a step of a job, after actions/checkout
- uses: localixai/localix-cli@v0
  id: llx
  env:
    OPENROUTER_API_KEY: ${{ secrets.OPENROUTER_API_KEY }}
    GH_TOKEN: ${{ github.token }} # read-only in this job; a second job posts the answer
    PR: ${{ github.event.pull_request.number }}
  with:
    model: anthropic/claude-haiku-5.5
    allow: bash
    schema: '{"type":"object","properties":{"summary":{"type":"string"}},"required":["summary"]}'
    prompt: |
      Review pull request #$PR with gh and git. Run something to confirm a problem
      before you report it.
```

The action, keys, limits and GitLab: [CI](docs/ci.md). Exit codes and the `--json` events: [Reference](docs/reference.md). Beside other agents' actions: [Compared](docs/compare.md).

## At your terminal

What finished goes into the terminal's own scrollback, so scrolling, selecting and copying stay the terminal's. Several sessions can work in one project at once, each with agents of its own. An answer is drawn as the model writes it, and may hold cards, figures and controls you work from the keyboard: a slider that recomputes a price, boxes to tick, a form whose button sends your next message (`widgets` in `~/.config/llx/settings.json` chooses which the model may use).

<p align="center">
  <img src="docs/assets/files-dark.svg" alt="An answer as llx draws it in a terminal: a file tree, code under its file's name, a diff, a formula, a quote with its source and a footnote" width="49%">
  <img src="docs/assets/report-dark.svg" alt="An answer as llx draws it in a terminal: figures side by side, a table, a task list, the case for and against, and sources by number" width="49%">
</p>

<p align="center">
  <sub>The renderer's own rows, written as SVG. The Markdown is read by <a href="https://github.com/localixai/flowdown">flowdown</a>, the lab's library.</sub>
</p>

| Key | What it does |
| :-- | :-- |
| <kbd>Enter</kbd> | Sends. While a task works, what you type goes to it, read at its next step |
| <kbd>Shift</kbd>+<kbd>Tab</kbd> | Goes round the modes: `default` → `plan` (read-only) → `bypass` → your own |
| <kbd>/</kbd> | The commands: `/login`, `/model`, `/mode`, `/new`, `/rewind`, `/diff`, `/copy`, `/usage` and more |
| <kbd>@</kbd> | Mentions a file of the project; a dragged file or picture is attached |
| <kbd>←</kbd> | On an empty prompt, lists the sessions in this project |
| <kbd>Tab</kbd> | On an empty prompt under an answer with controls, goes into it: <kbd>Tab</kbd> and the arrows walk them, <kbd>Space</kbd> presses, <kbd>Esc</kbd> comes back |
| <kbd>Ctrl</kbd>+<kbd>O</kbd> | Opens what the model thought, shown folded under `✻ Thinking` and kept as one line, and folds it again |
| <kbd>Esc</kbd>,&nbsp;<kbd>Ctrl</kbd>+<kbd>C</kbd> | Steps back out of what is open; <kbd>Ctrl</kbd>+<kbd>C</kbd> also stops work |

Every key and command: [Using llx](docs/usage.md#in-a-session).

## In your editor

Configure your client to run **`llx acp`**. It negotiates ACP v1 or v2 directly and uses the
editor's workspace and the normal `llx` permissions. Sign in from the editor (ChatGPT, OpenRouter
or a terminal sign-in) or once with `llx` → `/login`. A v2 client can also read the sign-in status
(`auth/status`) and route a provider through its own address and key (`providers/set`), which is
how a client on another device signs llx in. The thread switches the mode, model and
reasoning level, offers `/init`, `/diff`, `/status`, `/usage` and `/mode`, and shows the agents
llx starts as child sessions. The editor's MCP servers, local (stdio) or remote (Streamable
HTTP), are reached through `bash`'s `mcp` action; each use of a remote one asks for network
access as any command that needs it does. No daemon or editor-specific build is needed.

- **Zed:** add a custom external agent and set its command to the path to `llx`, arguments `acp`.
- **VS Code:** in Localix Code for VS Code, open Manage Agents and add `llx acp` under Add by command.
- **Terminal:** test the connection with `npx --yes acpx@0.22.0 --agent 'llx acp' exec 'Summarize this project'`.

[Editor setup and copyable settings](docs/editors.md) · [ACP reference](docs/reference.md#llx-acp)

## Plugins

llx loads plugins in the [Agent Plugins](https://github.com/agentplugins/agent-plugins-spec)
format, version 1.1.0: a folder with a `plugin.json`, and any of `skills/`, `mcp.json` and
`hooks.json`. Name a folder with `--plugin-dir` (repeat it), or list folders under `plugins` in
`~/.config/llx/settings.json` (a relative folder there is taken from `~/.config/llx`); a
repository never brings its own.

```bash
llx --plugin-dir ~/plugins/release-tools
llx exec --plugin-dir ./lint-policy "Fix the failing test"
```

- **Skills** add no tool: the model is told each one's name, description and where its
  `SKILL.md` is, and reads it with `bash` when a task matches. Each is also a command:
  `/summarize the March report` in a session or an editor asks for that skill by name.
- **MCP servers**, local (`stdio`) and remote (`streamable-http`), are reached through `bash`'s
  `mcp` action, in a session, `exec` and `llx acp` alike. A local one starts at its first use, in
  its plugin's folder, with its `env` and `PLUGIN_ROOT` and `PLUGIN_DATA` set. A remote one gets
  its fixed `headers` as written (llx's own MCP headers win over one of the same name), and each
  use asks for network access as an editor's server does; its address must be HTTPS unless it is
  `localhost` or a loopback IP. The legacy HTTP+SSE transport (`sse`) is skipped. When two plugins name a server alike, the later one's is
  `<plugin>:<name>`. A server's error reaches the model as the server wrote it; a call you stop
  is cancelled on the server, and a session's end gives each server time to exit.
- **Hooks** run as the specification defines them: `SessionStart`, `UserPromptSubmit` for each
  prompt and each message sent to a running task (a `deny` makes no request), `PreToolUse` before every call, before you are asked (`deny` refuses it,
  `allow` answers the question, never a `--deny` rule or the sandbox), `PostToolUse` after each
  result, and `Stop` (a `continue` is one more turn). A shell command, a file change and an MCP
  tool call carry the specification's portable profile, so one hook works across agents.

What does not conform is skipped and reported on stderr and in the log, and the rest loads.

## In other agents

Claude Code, Codex or a script of yours can call llx from its shell: `llx exec` hands a task to a helper on any model, so the agent's own tokens go where they matter, and `llx decide` picks one of a few options about some text in about a second. A skill tells any agent that takes skills when each pays:

```bash
npx skills add localixai/localix-cli
```

In Claude Code it is also a plugin: `/plugin install llx --marketplace localixai/localix-cli`. More: [In other agents](docs/agents.md).

## Documentation

All of it is also on [cli.localix.ai/docs](https://cli.localix.ai/docs).

| Guide | What it holds |
| :-- | :-- |
| [Installing llx](docs/install.md) | The install script, other ways, pinning a release, signing in |
| [Using llx](docs/usage.md) | The command line, a session key by key, models and local hosts, sessions, project instructions |
| [Modes and trust](docs/modes.md) | Modes, rules, approvals, the sandbox and its boundaries |
| [Tools](docs/tools.md) | The five tools: `bash`, `apply_patch`, `ask`, `agents`, `jobs` |
| [Editor setup](docs/editors.md) | Connect Zed, VS Code or another ACP client directly to `llx` |
| [CI](docs/ci.md) · [Recipes](docs/recipes.md) · [Examples](examples/README.md) | The GitHub Action, the two-job pattern, shell recipes, ready-made workflows |
| [In other agents](docs/agents.md) | Helpers on any model, `llx decide`, the skill |
| [Reference](docs/reference.md) · [Compared](docs/compare.md) | Exit codes, `--json` events, `llx decide`, `llx acp`; the action beside other agents' actions |
| [Architecture](ARCHITECTURE.md) · [Models](MODELS.md) · [Changelog](CHANGELOG.md) | The layers and their rules, the model catalog, what changed |

## Support

llx is free and made by a small lab without investors. If it saves you time, you can [buy us a coffee](https://buymeacoffee.com/localix).

## Contributing

Start with [CONTRIBUTING.md](CONTRIBUTING.md) and [ARCHITECTURE.md](ARCHITECTURE.md). Report vulnerabilities as [SECURITY.md](SECURITY.md) describes.

## License

llx is open source under the [MIT License](LICENSE), made by [Localix Lab](https://localix.ai), built and reviewed with Claude Fable 5.2.

Before Localix CLI, this repository was auto-copilot-cli (2023, TypeScript), its author's first AI command line. llx is its successor, written anew in Rust.

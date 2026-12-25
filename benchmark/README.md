# Benchmark

A check of llx as an agent, with Codex beside it to compare: the agent implements a small
TypeScript project for Bun, mends one, or answers from an MCP server, against acceptance tests
written in advance, which it may not change.
The tests score the work, so a run is judged by what passes, not by a model or by what the agent
says.
Run it often, after a change to the loop, the prompt, the tools or a provider and in between, and
read the rows of [HISTORY.md](HISTORY.md).

## The tasks

- `tasks/evalkit` (238 tests, the default): four libraries specified exactly in its README: an
  expression language, a SQL-like query over arrays, unified diffs and patches, and cron
  schedules. Hard enough that runs differ.
- `tasks/shopkit` (69 tests): six small modules (money, a cart, an LRU cache, CSV, semver, a
  router). Both agents solve it; a quick check that nothing broke.
- `tasks/debugkit` (307 tests, 38 of them failing): the two references above as one project with nine
  one-line faults in it. Reading, running and mending, with little to write.
- `tasks/mcpkit` (4 tests, never shown to the agent): a question over a shop's orders, answered
  through an MCP server that takes 74 calls, each made from what another returned. The server comes
  as a plugin: llx loads it, and Codex is given its server as its settings name one. By default each
  run meets the server for the first time; `--warm` is a server the agent has worked with, which llx
  knows more of, and `--far 200` one across the network.

Each task has `project/`, what the agent is given (the README, the tests, stubs that throw), and
`ref/`, a reference implementation that passes every test. `ref/` is never given to the agent.
`bun benchmark/run.ts --task <task> --check` checks a task after an edit: the two have the same
tests, `package.json` and `tsconfig.json`, the reference passes everything, and the stubs next to
nothing (fewer than a tenth of the tests), or the project fails as many as `task.json` says.

A task may also have `task.json` (its prompt, and how many tests fail before any work), `check/` (tests
the agent is not given, put beside its work for the score) and `plugin/` (what it is run with, copied
away from the answers).

## A run

```bash
cargo build --release
bun benchmark/run.ts --note "after the prompt change"      # evalkit, llx, one run, Jev on
bun benchmark/run.ts --task shopkit
bun benchmark/run.ts --agent codex                          # Codex on the same task
bun benchmark/run.ts --agent llx --agent codex              # both, at the same time
bun benchmark/run.ts --task shopkit --provider anthropic --model claude-sonnet-5-5 --agent llx --agent claude
bun benchmark/run.ts --agent base=llx:/path/to/old/llx --agent llx   # two builds of llx
```

`--agent [label=]kind[:path]` names an agent: `llx` (this repository's `target/release/llx`) or
`codex` (the `codex` on the `PATH`, signed in to ChatGPT) or `claude` (Claude Code on the `PATH`), with a label where two of a kind run
together. Each run copies `project/` into a fresh git repository in a temporary directory (outside
this one) and starts the agent there, every effect allowed:

- llx: `llx exec -y`, with `apply_patch` denied on the tests, `package.json` and `tsconfig.json`,
  and with its advisor (Jev, ARCHITECTURE.md C9: under `--reasoning auto` it picks the level the
  task is thought about at; it needs an OpenRouter key, `--no-advice` runs without it);
- Codex: `codex exec --dangerously-bypass-approvals-and-sandbox --ignore-user-config` (the
  person's `config.toml` left out, the sign-in kept). It has no deny rule; the prompt says the
  same to both.
- Claude Code: `claude -p --bare --dangerously-skip-permissions` in the task's directory, with
  `--model` and `--effort` the run's (`--reasoning`); `--bare` leaves out the person's hooks,
  plugins, memory and CLAUDE.md files, and reads the key from `ANTHROPIC_API_KEY` alone, which is
  given llx's own Anthropic key (`<config>/key-anthropic`) where unset, so both are billed alike.
  It has no deny rule either. Its stream counts a reply's output tokens as the reply began: the
  run's total is taken from its last event.

What the agents think with, and how a run is bounded:

- `--provider`, `--model` and `--reasoning`: default `openai`, `gpt-6-luna`, `low`; Codex takes
  the model and the level alone;
- `--timeout S`: each run's limit, 1200 s by default (llx's `--timeout`; both agents are killed
  60 s past it, which is Codex's only bound);
- `--parallel N`: at most N runs at once (4);
- `--repeat N`: N runs of each agent (1);
- `--no-advice`: llx without Jev;
- `--warm`: each agent does the task once first, uncounted, so its runs start with what llx keeps of
  an MCP server between sessions. What the runs leave of the task's server in `~/.config/llx/mcp` is
  taken out at the end;
- `--far MS`: each call of the task's MCP server takes MS milliseconds, as one across the network
  does. A server on this machine answers at once and hides whether calls are made together.

After a run, the fixed files are put back from the pristine copy, so an edit through the shell
cannot help, and a change to them is noted as tampered; then `bun test` is the score. It needs
`bun` and `git` on the `PATH`, and `codex` for Codex.

## Popular agents, one model

```bash
OPENROUTER_API_KEY=... bun benchmark/compare.ts                         # every agent on the PATH, three jobs, five runs each
OPENROUTER_API_KEY=... bun benchmark/compare.ts --agent llx=target/release/llx --keep benchmark/compare/<date>.json
```

llx, Codex CLI, Claude Code, OpenCode, pi and Copilot CLI on the MCP job (`--far 200`), `debugkit` and
`shopkit`, all with one model of OpenRouter's on one host at one level of thought. Their calls go
through a meter on this machine (`lib/meter.ts`), which puts the same model, host and level into
each, counts the tokens by the host's own word, and keeps the key: no agent is given it. Each agent
has a clean home of its own with the settings it comes with (`lib/setups.ts`), so nobody's sign-in,
instructions or plugins take part, and does the MCP job once, uncounted, before the runs that count.
Every run is written to `compare/<date>.json` as it ends. `--record FILE` keeps every call of the
model's too: what was sent, and what of it the host read from its cache. `--keep` takes an earlier file's rows for the
agents that are not run now. A host is not as fast at every hour, so the build of llx that ran beside
those agents is run again beside the new one, and what it took at both hours is kept too
(`compare/<date>-before-split-<hour>.json`, in UTC) and told under the table.

The server of the MCP job says that its tools only read, as they do, which some agents wait for
before they call any together. It counts its calls: an answer found with fewer than the 74 it takes
went round it, and is not solved.

## What a run is judged by

The task as a whole, from the prompt to the agent's last word:

- **solved**: every test passed (and how many did, of how many);
- **wall s**: the seconds the task took, split for llx into the model's (`model s`) and the rest
  (`the rest s`: llx and the tools, the commands, `bun test`);
- **turns**: the model's requests;
- **Jev**: how often llx's advisor sent the model back to work (it did until 2026-12-21, and the
  runs from before keep their count);
- **cost $**: what the run would cost at the model's price in the catalog (a ChatGPT sign-in pays
  nothing per run, but the price is how runs compare);
- **cache %**: the share of input tokens read from the prompt cache;
- the tokens in and out, the calls, the commands that failed (any that did not exit 0: a timeout,
  a signal, a call refused), the patches and those that failed, and whether the agent changed the
  fixed files (`tampered`).

## The results

Everything a run leaves is kept, in git, to read again later:

```text
results/<date>_<time>-<task>/
  run.json           what ran (the agents, their versions, the machine, its load) and each run's measures
  summary.md         the same as tables
  <agent>-<n>/       one run's logs, compressed:
    events.jsonl.gz    the agent's own events (llx's --json, Codex's --json)
    session.jsonl.gz   Codex's session file: each model request's tokens
    stderr.txt.gz      what it wrote on stderr (llx's advisor's words among them)
    test.txt.gz        `bun test` after the fixed files were put back
    src.tar.gz         the code it wrote
    answer.md          its last words
```

The cost is worked out the same way for every agent, from each model request's tokens at the
model's price in llx's catalog (`packages/providers/models`).

`HISTORY.md` is made again from every `run.json` after each run (`bun benchmark/run.ts --history`
makes it alone): a table a task, a row per agent per run: the model, whether it solved the task, its
medians and what the run was for (`--note`, so say what changed). A run is one by default (`--repeat N`
for more); compare rows of one task and one model.

Record on the Mac with nothing heavy running beside it (a build, Docker); the load is in each
summary.

## The harness's own tests

`bun test ./benchmark/lib` tests what reads an agent's logs, with no agent and no network. Not `bun test ./benchmark`: the tasks' acceptance
tests fail on their stubs.

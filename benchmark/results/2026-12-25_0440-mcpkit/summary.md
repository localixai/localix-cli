# mcpkit, 2026-12-25 04:40

MCP servers called by programs (B12), a server never met; beside 0.14.1 and the shell's mcp of 2026-12-25 01:16

4 tests; gpt-6-luna (openai), reasoning low; llx's advisor (Jev) off; 300 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 11.7.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | 392a9e03 | 4594816 | a2a5b628f54f |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 4/4 | 14.6 | 14.1 | 0.5 | 7 | 0 | 0.0011 | 83 | 35334 | 459 | 6 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 20.2 | 19.9 | 0.3 | 7 | 0 | 0.0012 | 83 | 35693 | 695 | 6 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 9.6 | 9 | 0.6 | 4 | 0 | 0.0008 | 73 | 18496 | 298 | 3 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 9.5 | 9.2 | 0.3 | 4 | 0 | 0.0008 | 72 | 18683 | 319 | 3 | 0 | 0 | 0 | 0 |
| programs | 4 | yes | 4/4 | 21.9 | 21.6 | 0.3 | 8 | 0 | 0.0014 | 85 | 42402 | 741 | 7 | 0 | 0 | 0 | 0 |
| programs | 5 | yes | 4/4 | 8.5 | 8.2 | 0.3 | 3 | 0 | 0.0007 | 65 | 13304 | 287 | 2 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

# mcpkit, 2026-12-25 04:38

MCP servers called by programs (B12), a server never met; beside 0.14.1 and the shell's mcp of 2026-12-25 00:37

4 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; 300 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 16.7.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | 392a9e03 | 4594816 | a2a5b628f54f |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 4/4 | 17.4 | 17.1 | 0.3 | 6 | 0 | 0.0094 | 80 | 31401 | 400 | 5 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 15.1 | 14.7 | 0.4 | 6 | 0 | 0.0086 | 81 | 29194 | 372 | 5 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 13.1 | 12.7 | 0.4 | 6 | 0 | 0.0088 | 81 | 29931 | 364 | 5 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 14.9 | 14.6 | 0.3 | 6 | 0 | 0.0068 | 89 | 31321 | 388 | 5 | 0 | 0 | 0 | 0 |
| programs | 4 | yes | 4/4 | 13.6 | 13.3 | 0.3 | 6 | 0 | 0.0063 | 90 | 29929 | 384 | 5 | 0 | 0 | 0 | 0 |
| programs | 5 | yes | 4/4 | 15 | 14.7 | 0.3 | 6 | 0 | 0.0090 | 81 | 29965 | 401 | 5 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

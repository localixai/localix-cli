# shopkit, 2026-12-25 04:42

Programs over MCP servers: a session with none sends the same first request as before, byte for byte

69 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; 600 s a run, runs an agent: 3; Darwin arm64 26.6.2, load 11.1.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | 392a9e03 | 4594816 | a2a5b628f54f |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 69/69 | 74.6 | 74.5 | 0.1 | 5 | 0 | 0.0352 | 70 | 48576 | 3793 | 4 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 69/69 | 74.9 | 74.8 | 0.1 | 5 | 0 | 0.0331 | 75 | 48659 | 3795 | 4 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 69/69 | 73.9 | 73.7 | 0.2 | 4 | 0 | 0.0323 | 65 | 34675 | 3811 | 3 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

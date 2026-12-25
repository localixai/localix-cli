# debugkit, 2026-12-25 04:41

Programs over MCP servers: a session with none sends the same first request as before, byte for byte

307 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; 600 s a run, runs an agent: 3; Darwin arm64 26.6.2, load 10.7.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | 392a9e03 | 4594816 | a2a5b628f54f |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 307/307 | 25.2 | 25 | 0.2 | 6 | 0 | 0.0351 | 78 | 124538 | 639 | 5 | 1 | 1 | 0 | 0 |
| programs | 1 | yes | 307/307 | 21.8 | 21.5 | 0.3 | 6 | 0 | 0.0423 | 79 | 155671 | 764 | 5 | 0 | 1 | 0 | 0 |
| programs | 2 | yes | 307/307 | 24.7 | 24.3 | 0.4 | 7 | 0 | 0.0433 | 83 | 185046 | 735 | 6 | 0 | 1 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

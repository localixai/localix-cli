# mcpkit, 2026-12-25 05:52

Programs whose variables are named to the model and whose calls are asked for together

4 tests; gpt-6-luna (openai), reasoning low; llx's advisor (Jev) off; 1200 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 2.7.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | dc8c4d67 | 4594800 | 50b0ac7c1bad |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 4/4 | 11.6 | 11.3 | 0.3 | 4 | 0 | 0.0008 | 73 | 18424 | 425 | 3 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 12.5 | 12.2 | 0.3 | 5 | 0 | 0.0009 | 78 | 24339 | 395 | 4 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 19.1 | 18.8 | 0.3 | 8 | 0 | 0.0013 | 85 | 43496 | 517 | 7 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 8.6 | 8.1 | 0.5 | 3 | 0 | 0.0007 | 65 | 13513 | 288 | 2 | 0 | 0 | 0 | 0 |
| programs | 4 | yes | 4/4 | 9.8 | 9.5 | 0.3 | 4 | 0 | 0.0008 | 73 | 18349 | 354 | 3 | 0 | 0 | 0 | 0 |
| programs | 5 | yes | 4/4 | 16.6 | 16.2 | 0.4 | 7 | 0 | 0.0009 | 92 | 35470 | 587 | 6 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

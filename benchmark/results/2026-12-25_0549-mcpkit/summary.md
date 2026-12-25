# mcpkit, 2026-12-25 05:49

Programs whose variables are named to the model and whose calls are asked for together

4 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; 1200 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 3.8.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | dc8c4d67 | 4594800 | 50b0ac7c1bad |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 4/4 | 14.6 | 14 | 0.6 | 6 | 0 | 0.0088 | 81 | 29329 | 407 | 5 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 17.4 | 16.9 | 0.5 | 6 | 0 | 0.0095 | 80 | 31866 | 400 | 5 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 12.9 | 12.4 | 0.5 | 6 | 0 | 0.0091 | 81 | 30456 | 387 | 5 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 15.2 | 14.9 | 0.3 | 6 | 0 | 0.0064 | 90 | 30418 | 385 | 5 | 0 | 0 | 0 | 0 |
| programs | 4 | yes | 4/4 | 14.7 | 14.1 | 0.6 | 6 | 0 | 0.0087 | 81 | 29310 | 391 | 5 | 0 | 0 | 0 | 0 |
| programs | 5 | yes | 4/4 | 14.4 | 13.7 | 0.7 | 6 | 0 | 0.0083 | 81 | 28066 | 390 | 5 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

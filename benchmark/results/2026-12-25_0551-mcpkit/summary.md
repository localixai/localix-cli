# mcpkit, 2026-12-25 05:51

Programs whose variables are named to the model and whose calls are asked for together

4 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; each agent did the task once before; each call of the server takes 200 ms; 1200 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 2.9.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | dc8c4d67 | 4594800 | 50b0ac7c1bad |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 4/4 | 11.5 | 9.8 | 1.7 | 2 | 0 | 0.0041 | 79 | 9351 | 359 | 1 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 9.7 | 8 | 1.7 | 2 | 0 | 0.0040 | 79 | 9364 | 329 | 1 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 9.6 | 7.9 | 1.7 | 2 | 0 | 0.0039 | 79 | 9352 | 317 | 1 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 11.5 | 9.8 | 1.7 | 3 | 0 | 0.0044 | 86 | 14201 | 355 | 2 | 0 | 0 | 0 | 0 |
| programs | 4 | yes | 4/4 | 9.7 | 8 | 1.7 | 2 | 0 | 0.0038 | 79 | 9326 | 313 | 1 | 0 | 0 | 0 | 0 |
| programs | 5 | yes | 4/4 | 10.9 | 9.2 | 1.7 | 3 | 0 | 0.0041 | 86 | 14112 | 314 | 2 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

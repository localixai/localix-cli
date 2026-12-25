# mcpkit, 2026-12-25 05:54

Programs whose variables are named to the model and whose calls are asked for together

4 tests; gpt-6-luna (openai), reasoning low; llx's advisor (Jev) off; each agent did the task once before; each call of the server takes 200 ms; 1200 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 1.9.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | dc8c4d67 | 4594800 | 50b0ac7c1bad |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 4/4 | 11.1 | 9.3 | 1.8 | 3 | 0 | 0.0008 | 65 | 14227 | 363 | 2 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 8 | 6.3 | 1.7 | 2 | 0 | 0.0006 | 48 | 9231 | 250 | 1 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 8.1 | 6.3 | 1.8 | 2 | 0 | 0.0004 | 79 | 9248 | 264 | 1 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 11.2 | 9.4 | 1.8 | 3 | 0 | 0.0005 | 85 | 14152 | 344 | 2 | 0 | 0 | 0 | 0 |
| programs | 4 | yes | 4/4 | 13.6 | 7.4 | 6.2 | 2 | 0 | 0.0007 | 48 | 9295 | 312 | 1 | 0 | 0 | 0 | 0 |
| programs | 5 | yes | 4/4 | 9.3 | 7.5 | 1.8 | 2 | 0 | 0.0007 | 48 | 9303 | 314 | 1 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

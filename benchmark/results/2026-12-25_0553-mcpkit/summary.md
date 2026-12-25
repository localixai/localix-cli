# mcpkit, 2026-12-25 05:53

Programs whose variables are named to the model and whose calls are asked for together

4 tests; gpt-6-luna (openai), reasoning low; llx's advisor (Jev) off; each agent did the task once before; 1200 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 2.8.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | dc8c4d67 | 4594800 | 50b0ac7c1bad |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 4/4 | 16 | 15.9 | 0.1 | 7 | 0 | 0.0013 | 83 | 41152 | 445 | 6 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 9.5 | 9.4 | 0.1 | 3 | 0 | 0.0008 | 65 | 14180 | 359 | 2 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 10 | 9.9 | 0.1 | 3 | 0 | 0.0008 | 65 | 14246 | 384 | 2 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 9.4 | 9.3 | 0.1 | 3 | 0 | 0.0008 | 65 | 14177 | 344 | 2 | 0 | 0 | 0 | 0 |
| programs | 4 | yes | 4/4 | 8.3 | 8.2 | 0.1 | 3 | 0 | 0.0007 | 66 | 14090 | 283 | 2 | 0 | 0 | 0 | 0 |
| programs | 5 | yes | 4/4 | 6.6 | 6.5 | 0.1 | 2 | 0 | 0.0006 | 48 | 9241 | 254 | 1 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

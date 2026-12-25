# mcpkit, 2026-12-25 05:50

Programs whose variables are named to the model and whose calls are asked for together

4 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; each agent did the task once before; 1200 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 3.8.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| programs | llx | dc8c4d67 | 4594800 | 50b0ac7c1bad |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| programs | 0 | yes | 4/4 | 8.2 | 8.1 | 0.1 | 2 | 0 | 0.0039 | 79 | 9366 | 325 | 1 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 8.4 | 8.3 | 0.1 | 2 | 0 | 0.0039 | 79 | 9358 | 323 | 1 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 8.7 | 8.6 | 0.1 | 2 | 0 | 0.0038 | 80 | 9317 | 309 | 1 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 12.4 | 12.2 | 0.2 | 3 | 0 | 0.0047 | 86 | 14270 | 409 | 2 | 0 | 0 | 0 | 0 |
| programs | 4 | yes | 4/4 | 9.9 | 9.8 | 0.1 | 3 | 0 | 0.0042 | 86 | 14189 | 331 | 2 | 0 | 0 | 0 | 0 |
| programs | 5 | yes | 4/4 | 10.7 | 10.6 | 0.1 | 3 | 0 | 0.0043 | 86 | 14174 | 340 | 2 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

# debugkit, 2026-12-25 00:38

MCP servers as a command of the shell (code-mode) beside 0.14.1; the first run on Terra

307 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; 900 s a run, runs an agent: 3; Darwin arm64 26.6.2, load 5.7.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3855360 | 2e600318b34d |
| code-mode | llx | de9d1675 | 3905312 | 75474d50ddd5 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | yes | 307/307 | 27.9 | 27.4 | 0.5 | 11 | 0 | 0.0383 | 89 | 214457 | 869 | 10 | 2 | 2 | 0 | 0 |
| code-mode | 0 | yes | 307/307 | 22.4 | 22.1 | 0.3 | 6 | 0 | 0.0433 | 79 | 157646 | 779 | 5 | 0 | 1 | 0 | 0 |
| 0.14.1 | 1 | yes | 307/307 | 25.7 | 25.4 | 0.3 | 9 | 0 | 0.0446 | 85 | 210424 | 900 | 8 | 0 | 1 | 0 | 0 |
| code-mode | 1 | yes | 307/307 | 22.5 | 22.2 | 0.3 | 7 | 0 | 0.0357 | 83 | 152366 | 795 | 6 | 1 | 1 | 0 | 0 |
| 0.14.1 | 2 | yes | 307/307 | 24.5 | 23.8 | 0.7 | 11 | 0 | 0.0361 | 89 | 207373 | 809 | 10 | 2 | 2 | 0 | 0 |
| code-mode | 2 | yes | 307/307 | 22.7 | 22.1 | 0.6 | 7 | 0 | 0.0435 | 84 | 191978 | 822 | 6 | 0 | 1 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

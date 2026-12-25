# shopkit, 2026-12-25 00:39

MCP servers as a command of the shell (code-mode) beside 0.14.1; the first run on Terra

69 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; 900 s a run, runs an agent: 3; Darwin arm64 26.6.2, load 6.4.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3855360 | 2e600318b34d |
| code-mode | llx | de9d1675 | 3905312 | 75474d50ddd5 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | yes | 69/69 | 76.7 | 76.5 | 0.2 | 5 | 0 | 0.0346 | 75 | 50937 | 3960 | 4 | 1 | 0 | 0 | 0 |
| code-mode | 0 | yes | 69/69 | 75.8 | 75.7 | 0.1 | 4 | 0 | 0.0353 | 58 | 35048 | 3945 | 3 | 0 | 0 | 0 | 0 |
| 0.14.1 | 1 | yes | 69/69 | 73.6 | 73.5 | 0.1 | 4 | 0 | 0.0325 | 65 | 34782 | 3843 | 3 | 0 | 0 | 0 | 0 |
| code-mode | 1 | yes | 69/69 | 74.3 | 74.1 | 0.2 | 4 | 0 | 0.0320 | 65 | 34667 | 3771 | 3 | 0 | 0 | 0 | 0 |
| 0.14.1 | 2 | yes | 69/69 | 74.2 | 74 | 0.2 | 4 | 0 | 0.0327 | 65 | 34783 | 3886 | 3 | 0 | 0 | 0 | 0 |
| code-mode | 2 | yes | 69/69 | 72.4 | 72.3 | 0.1 | 4 | 0 | 0.0320 | 65 | 34664 | 3763 | 3 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

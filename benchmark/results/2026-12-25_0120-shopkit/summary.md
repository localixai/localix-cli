# shopkit, 2026-12-25 01:20

MCP servers as a command of the shell (code-mode) beside 0.14.1, on Luna to compare with Terra

69 tests; gpt-6-luna (openai), reasoning low; llx's advisor (Jev) off; 900 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 8.5.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3855360 | 2e600318b34d |
| code-mode | llx | 4672d77e | 3905312 | 75474d50ddd5 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | yes | 69/69 | 86.9 | 86.7 | 0.2 | 9 | 0 | 0.0048 | 85 | 110718 | 4432 | 8 | 1 | 4 | 1 | 0 |
| code-mode | 0 | yes | 69/69 | 86.4 | 85.8 | 0.6 | 9 | 0 | 0.0043 | 88 | 104846 | 4251 | 10 | 2 | 4 | 0 | 0 |
| 0.14.1 | 1 | yes | 69/69 | 94 | 93.8 | 0.2 | 8 | 0 | 0.0047 | 83 | 90543 | 4794 | 9 | 0 | 4 | 0 | 0 |
| code-mode | 1 | yes | 69/69 | 92 | 90.7 | 1.3 | 8 | 0 | 0.0045 | 85 | 94042 | 4716 | 9 | 2 | 3 | 0 | 0 |
| 0.14.1 | 2 | yes | 69/69 | 82.2 | 82 | 0.2 | 8 | 0 | 0.0044 | 84 | 94295 | 4213 | 8 | 1 | 3 | 0 | 0 |
| code-mode | 2 | yes | 69/69 | 160.4 | 159.1 | 1.3 | 25 | 0 | 0.0099 | 95 | 424174 | 7478 | 27 | 6 | 16 | 0 | 0 |
| 0.14.1 | 3 | yes | 69/69 | 80.3 | 80.2 | 0.1 | 6 | 0 | 0.0041 | 77 | 64191 | 4192 | 8 | 0 | 2 | 0 | 0 |
| code-mode | 3 | yes | 69/69 | 80.9 | 80.7 | 0.2 | 11 | 0 | 0.0048 | 88 | 136154 | 4002 | 11 | 2 | 5 | 0 | 0 |
| 0.14.1 | 4 | yes | 69/69 | 68 | 67.9 | 0.1 | 5 | 0 | 0.0035 | 70 | 47239 | 3534 | 6 | 0 | 1 | 0 | 0 |
| code-mode | 4 | no | 62/69 | 98.5 | 98.2 | 0.3 | 14 | 0 | 0.0059 | 91 | 191557 | 4835 | 15 | 4 | 6 | 0 | 0 |
| 0.14.1 | 5 | yes | 69/69 | 83.6 | 83.4 | 0.2 | 9 | 0 | 0.0047 | 85 | 109728 | 4299 | 9 | 1 | 4 | 0 | 0 |
| code-mode | 5 | yes | 69/69 | 68.2 | 68.1 | 0.1 | 6 | 0 | 0.0036 | 76 | 59953 | 3522 | 7 | 0 | 2 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

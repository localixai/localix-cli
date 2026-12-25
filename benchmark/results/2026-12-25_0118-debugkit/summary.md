# debugkit, 2026-12-25 01:18

MCP servers as a command of the shell (code-mode) beside 0.14.1, on Luna to compare with Terra

307 tests; gpt-6-luna (openai), reasoning low; llx's advisor (Jev) off; 900 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 7.9.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3855360 | 2e600318b34d |
| code-mode | llx | 4672d77e | 3905312 | 75474d50ddd5 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | no | 274/307 | 48.1 | 47.7 | 0.4 | 11 | 0 | 0.0104 | 89 | 458785 | 2147 | 12 | 1 | 4 | 3 | 0 |
| code-mode | 0 | yes | 307/307 | 51.7 | 51.1 | 0.6 | 18 | 0 | 0.0149 | 93 | 874365 | 1913 | 19 | 2 | 8 | 1 | 0 |
| 0.14.1 | 1 | yes | 307/307 | 79.1 | 78.5 | 0.6 | 20 | 0 | 0.0161 | 94 | 933221 | 3349 | 21 | 5 | 9 | 3 | 0 |
| code-mode | 1 | yes | 307/307 | 76.6 | 76 | 0.6 | 20 | 0 | 0.0158 | 94 | 942444 | 2729 | 21 | 4 | 10 | 2 | 0 |
| 0.14.1 | 2 | no | 303/307 | 72.5 | 71.3 | 1.2 | 18 | 0 | 0.0183 | 93 | 1002820 | 3105 | 19 | 7 | 7 | 1 | 0 |
| code-mode | 2 | yes | 307/307 | 28.1 | 27.8 | 0.3 | 8 | 0 | 0.0089 | 82 | 321881 | 1109 | 9 | 2 | 2 | 0 | 0 |
| 0.14.1 | 3 | no | 301/307 | 52.6 | 51.9 | 0.7 | 14 | 0 | 0.0114 | 91 | 573687 | 2259 | 15 | 1 | 4 | 1 | 0 |
| code-mode | 3 | yes | 307/307 | 74.1 | 73.3 | 0.8 | 16 | 0 | 0.0140 | 92 | 731652 | 3082 | 17 | 4 | 5 | 3 | 0 |
| 0.14.1 | 4 | yes | 307/307 | 71.5 | 70.9 | 0.6 | 19 | 0 | 0.0146 | 94 | 864094 | 2292 | 20 | 3 | 8 | 0 | 0 |
| code-mode | 4 | no | 303/307 | 61.1 | 60.5 | 0.6 | 15 | 0 | 0.0140 | 92 | 720409 | 2600 | 16 | 3 | 3 | 3 | 0 |
| 0.14.1 | 5 | yes | 307/307 | 46.6 | 45.9 | 0.7 | 12 | 0 | 0.0108 | 90 | 516339 | 1866 | 13 | 3 | 5 | 1 | 0 |
| code-mode | 5 | yes | 307/307 | 80.1 | 79.2 | 0.9 | 23 | 0 | 0.0177 | 95 | 1116688 | 2901 | 24 | 4 | 9 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

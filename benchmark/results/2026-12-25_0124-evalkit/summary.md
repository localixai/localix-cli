# evalkit, 2026-12-25 01:24

MCP servers as a command of the shell (code-mode) beside 0.14.1, on Luna to compare with Terra

238 tests; gpt-6-luna (openai), reasoning low; llx's advisor (Jev) off; 900 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 12.6.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3855360 | 2e600318b34d |
| code-mode | llx | 4672d77e | 3905312 | 75474d50ddd5 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | no | 69/238 | 82.7 | 59.6 | 23.1 | 6 | 0 | 0.0081 | 71 | 184534 | 2887 | 6 | 1 | 0 | 0 | 0 |
| code-mode | 0 | no | 95/238 | 204.2 | 183.7 | 20.5 | 9 | 0 | 0.0132 | 81 | 324744 | 9144 | 9 | 1 | 0 | 0 | 0 |
| 0.14.1 | 1 | no | 180/238 | 479.4 | 277.3 | 202.1 | 22 | 0 | 0.0284 | 93 | 1311501 | 13665 | 23 | 3 | 9 | 0 | 0 |
| code-mode | 1 | no | 139/238 | 173 | 104.3 | 68.7 | 5 | 0 | 0.0091 | 62 | 145598 | 5365 | 5 | 1 | 0 | 0 | 0 |
| 0.14.1 | 2 | no | 221/238 | 203.2 | 87.3 | 115.9 | 12 | 0 | 0.0135 | 87 | 523753 | 4346 | 13 | 2 | 0 | 0 | 0 |
| code-mode | 2 | no | 100/238 | 143.7 | 100.6 | 43.1 | 9 | 0 | 0.0073 | 79 | 160905 | 5196 | 9 | 1 | 5 | 1 | 0 |
| 0.14.1 | 3 | no | 185/238 | 362 | 248.8 | 113.2 | 12 | 0 | 0.0183 | 88 | 599676 | 12030 | 13 | 1 | 0 | 0 | 0 |
| code-mode | 3 | no | 146/238 | 184.6 | 113.8 | 70.8 | 10 | 0 | 0.0114 | 83 | 345285 | 5700 | 11 | 1 | 4 | 0 | 0 |
| 0.14.1 | 4 | no | 0/238 | 442.4 | 211.2 | 231.2 | 17 | 0 | 0.0215 | 91 | 885880 | 10182 | 18 | 3 | 0 | 0 | 0 |
| code-mode | 4 | no | 160/238 | 395.3 | 244.8 | 150.5 | 23 | 0 | 0.0256 | 93 | 1200159 | 12177 | 24 | 4 | 12 | 0 | 0 |
| 0.14.1 | 5 | no | 139/238 | 212.1 | 106.3 | 105.8 | 7 | 0 | 0.0077 | 77 | 161858 | 5435 | 10 | 1 | 0 | 0 | 0 |
| code-mode | 5 | no | 51/238 | 198.2 | 120.5 | 77.7 | 9 | 0 | 0.0116 | 81 | 321039 | 5985 | 10 | 1 | 5 | 1 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

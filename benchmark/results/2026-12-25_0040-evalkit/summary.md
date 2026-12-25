# evalkit, 2026-12-25 00:40

MCP servers as a command of the shell (code-mode) beside 0.14.1; the first run on Terra

238 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; 900 s a run, runs an agent: 3; Darwin arm64 26.6.2, load 5.3.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3855360 | 2e600318b34d |
| code-mode | llx | de9d1675 | 3905312 | 75474d50ddd5 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | yes | 238/238 | 202.2 | 201.7 | 0.5 | 9 | 0 | 0.0836 | 85 | 166403 | 10462 | 8 | 0 | 0 | 0 | 0 |
| code-mode | 0 | no | 165/238 | 132.1 | 131.7 | 0.4 | 7 | 0 | 0.0680 | 74 | 123350 | 6263 | 6 | 2 | 0 | 0 | 0 |
| 0.14.1 | 1 | yes | 238/238 | 189 | 188.7 | 0.3 | 6 | 0 | 0.0786 | 74 | 97392 | 9981 | 5 | 0 | 0 | 0 | 0 |
| code-mode | 1 | no | 165/238 | 130.1 | 129.8 | 0.3 | 7 | 0 | 0.0687 | 74 | 122564 | 6434 | 6 | 2 | 0 | 0 | 0 |
| 0.14.1 | 2 | yes | 238/238 | 206.2 | 205.7 | 0.5 | 11 | 0 | 0.1114 | 87 | 346919 | 10506 | 10 | 1 | 0 | 0 | 0 |
| code-mode | 2 | yes | 238/238 | 190.5 | 190 | 0.5 | 9 | 0 | 0.0922 | 82 | 197791 | 9698 | 8 | 2 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

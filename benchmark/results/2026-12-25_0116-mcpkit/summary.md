# mcpkit, 2026-12-25 01:16

MCP servers as a command of the shell (code-mode) beside 0.14.1, on Luna to compare with Terra

4 tests; gpt-6-luna (openai), reasoning low; llx's advisor (Jev) off; 900 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 8.4.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3855360 | 2e600318b34d |
| code-mode | llx | 4672d77e | 3905312 | 75474d50ddd5 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | yes | 4/4 | 98.7 | 98.2 | 0.5 | 38 | 0 | 0.0062 | 93 | 282245 | 3243 | 77 | 76 | 0 | 0 | 0 |
| code-mode | 0 | no | 3/4 | 27.1 | 26.3 | 0.8 | 9 | 0 | 0.0025 | 80 | 72397 | 869 | 8 | 0 | 0 | 0 | 0 |
| 0.14.1 | 1 | yes | 4/4 | 69.2 | 68.9 | 0.3 | 11 | 0 | 0.0043 | 82 | 102901 | 3152 | 78 | 76 | 0 | 0 | 0 |
| code-mode | 1 | yes | 4/4 | 26.9 | 26.1 | 0.8 | 9 | 0 | 0.0026 | 79 | 72880 | 956 | 8 | 0 | 0 | 0 | 0 |
| 0.14.1 | 2 | no | 3/4 | 70.6 | 70.3 | 0.3 | 11 | 0 | 0.0042 | 80 | 94848 | 3071 | 78 | 76 | 0 | 0 | 0 |
| code-mode | 2 | no | 3/4 | 23.4 | 22.5 | 0.9 | 9 | 0 | 0.0025 | 80 | 72577 | 881 | 8 | 0 | 0 | 0 | 0 |
| 0.14.1 | 3 | no | 0/4 | 48.2 | 47.9 | 0.3 | 11 | 0 | 0.0029 | 83 | 78884 | 1924 | 55 | 55 | 0 | 0 | 0 |
| code-mode | 3 | no | 1/4 | 22.2 | 21.4 | 0.8 | 9 | 0 | 0.0024 | 80 | 72039 | 755 | 8 | 0 | 0 | 0 | 0 |
| 0.14.1 | 4 | yes | 4/4 | 66.7 | 66.4 | 0.3 | 9 | 0 | 0.0040 | 73 | 71147 | 3207 | 77 | 76 | 0 | 0 | 0 |
| code-mode | 4 | yes | 4/4 | 15.1 | 14.4 | 0.7 | 7 | 0 | 0.0011 | 83 | 35003 | 522 | 6 | 0 | 1 | 0 | 0 |
| 0.14.1 | 5 | yes | 4/4 | 64.5 | 64.1 | 0.4 | 9 | 0 | 0.0039 | 74 | 70866 | 3063 | 77 | 76 | 0 | 0 | 0 |
| code-mode | 5 | yes | 4/4 | 17.3 | 16.1 | 1.2 | 5 | 0 | 0.0010 | 76 | 23668 | 570 | 4 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

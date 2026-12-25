# mcpkit, 2026-12-25 00:37

MCP servers as a command of the shell (code-mode) beside 0.14.1; the first run on Terra

4 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; 900 s a run, runs an agent: 3; Darwin arm64 26.6.2, load 6.5.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3855360 | 2e600318b34d |
| code-mode | llx | de9d1675 | 3905312 | 75474d50ddd5 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | yes | 4/4 | 63.1 | 62.8 | 0.3 | 9 | 0 | 0.0358 | 74 | 70818 | 2911 | 77 | 76 | 0 | 0 | 0 |
| code-mode | 0 | yes | 4/4 | 23.3 | 22.6 | 0.7 | 6 | 0 | 0.0099 | 80 | 28299 | 651 | 5 | 0 | 0 | 0 | 0 |
| 0.14.1 | 1 | yes | 4/4 | 64.8 | 64.5 | 0.3 | 9 | 0 | 0.0365 | 74 | 70883 | 3028 | 77 | 76 | 0 | 0 | 0 |
| code-mode | 1 | yes | 4/4 | 14.9 | 14.2 | 0.7 | 6 | 0 | 0.0088 | 81 | 27826 | 461 | 5 | 0 | 0 | 0 | 0 |
| 0.14.1 | 2 | yes | 4/4 | 63.2 | 62.9 | 0.3 | 9 | 0 | 0.0363 | 74 | 70742 | 3013 | 77 | 76 | 0 | 0 | 0 |
| code-mode | 2 | yes | 4/4 | 17.2 | 16.5 | 0.7 | 6 | 0 | 0.0089 | 81 | 27866 | 473 | 5 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

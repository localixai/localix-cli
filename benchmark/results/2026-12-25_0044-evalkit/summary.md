# evalkit, 2026-12-25 00:44

Again, six runs each: did code-mode solve fewer, or was it chance?

238 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; 900 s a run, runs an agent: 6; Darwin arm64 26.6.2, load 2.7.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3855360 | 2e600318b34d |
| code-mode | llx | de9d1675 | 3905312 | 75474d50ddd5 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | yes | 238/238 | 189.3 | 188.7 | 0.6 | 9 | 0 | 0.0961 | 81 | 202588 | 9757 | 8 | 2 | 0 | 0 | 0 |
| code-mode | 0 | yes | 238/238 | 215.3 | 214.7 | 0.6 | 11 | 0 | 0.1080 | 88 | 321969 | 10757 | 10 | 1 | 0 | 0 | 0 |
| 0.14.1 | 1 | yes | 238/238 | 205.1 | 204.6 | 0.5 | 10 | 0 | 0.0867 | 87 | 191748 | 10573 | 9 | 2 | 0 | 0 | 0 |
| code-mode | 1 | yes | 238/238 | 190.6 | 190.2 | 0.4 | 7 | 0 | 0.0806 | 79 | 122274 | 9929 | 6 | 0 | 0 | 0 | 0 |
| 0.14.1 | 2 | yes | 238/238 | 193.2 | 192.6 | 0.6 | 8 | 0 | 0.0923 | 80 | 185131 | 9633 | 7 | 2 | 0 | 0 | 0 |
| code-mode | 2 | yes | 238/238 | 201.2 | 200.7 | 0.5 | 9 | 0 | 0.0946 | 82 | 199966 | 10044 | 8 | 2 | 0 | 0 | 0 |
| 0.14.1 | 3 | yes | 238/238 | 186.8 | 186.1 | 0.7 | 9 | 0 | 0.0805 | 85 | 166906 | 9774 | 8 | 0 | 0 | 0 | 0 |
| code-mode | 3 | yes | 238/238 | 196.3 | 195.8 | 0.5 | 10 | 0 | 0.0832 | 87 | 192962 | 9964 | 9 | 0 | 0 | 0 | 0 |
| 0.14.1 | 4 | yes | 238/238 | 189.7 | 189.3 | 0.4 | 9 | 0 | 0.0794 | 85 | 158842 | 9821 | 8 | 1 | 0 | 0 | 0 |
| code-mode | 4 | yes | 238/238 | 204.2 | 203.7 | 0.5 | 10 | 0 | 0.0966 | 84 | 223093 | 10127 | 9 | 2 | 0 | 0 | 0 |
| 0.14.1 | 5 | yes | 238/238 | 198.7 | 198.2 | 0.5 | 9 | 0 | 0.0838 | 84 | 164320 | 10174 | 8 | 1 | 0 | 0 | 0 |
| code-mode | 5 | no | 93/238 | 61.8 | 61.5 | 0.3 | 6 | 0 | 0.0337 | 81 | 84652 | 2905 | 5 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

# mcpkit, 2026-12-25 05:32

A server 200 ms away: 0.14.1, the programs of c7c3e99e (before), and with their variables named and the first words on calling together (programs)

4 tests; gpt-6-luna (openai), reasoning low; llx's advisor (Jev) off; each agent did the task once before; each call of the server takes 200 ms; 1200 s a run, runs an agent: 4; Darwin arm64 26.6.2, load 4.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3871968 | ca90c0261009 |
| before | llx | c7c3e99e | 4594816 | a2a5b628f54f |
| programs | llx | c7b6a895 | 4594800 | 9f1b3b4b0352 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | yes | 4/4 | 82.9 | 67.7 | 15.2 | 10 | 0 | 0.0042 | 81 | 98154 | 3128 | 77 | 75 | 0 | 0 | 0 |
| before | 0 | yes | 4/4 | 26.5 | 10.7 | 15.8 | 4 | 0 | 0.0009 | 73 | 19518 | 407 | 3 | 0 | 0 | 0 | 0 |
| programs | 0 | yes | 4/4 | 22.4 | 7.3 | 15.1 | 2 | 0 | 0.0007 | 48 | 9250 | 292 | 1 | 0 | 0 | 0 | 0 |
| 0.14.1 | 1 | yes | 4/4 | 82.5 | 67.4 | 15.1 | 9 | 0 | 0.0041 | 76 | 79766 | 3145 | 76 | 75 | 0 | 0 | 0 |
| before | 1 | yes | 4/4 | 25 | 9.8 | 15.2 | 3 | 0 | 0.0008 | 65 | 14024 | 382 | 2 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 25.1 | 10 | 15.1 | 3 | 0 | 0.0008 | 65 | 14179 | 377 | 2 | 0 | 0 | 0 | 0 |
| 0.14.1 | 2 | no | 3/4 | 88.6 | 73.6 | 15 | 9 | 0 | 0.0039 | 74 | 70884 | 3055 | 77 | 76 | 0 | 0 | 0 |
| before | 2 | yes | 4/4 | 22.5 | 7.4 | 15.1 | 2 | 0 | 0.0004 | 79 | 9154 | 308 | 1 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 22.5 | 7.4 | 15.1 | 2 | 0 | 0.0007 | 48 | 9235 | 282 | 1 | 0 | 0 | 0 | 0 |
| 0.14.1 | 3 | no | 3/4 | 82.9 | 67.8 | 15.1 | 10 | 0 | 0.0040 | 78 | 83709 | 3049 | 77 | 76 | 0 | 0 | 0 |
| before | 3 | yes | 4/4 | 22.4 | 7.3 | 15.1 | 2 | 0 | 0.0006 | 48 | 9104 | 259 | 1 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 27.6 | 11.8 | 15.8 | 4 | 0 | 0.0009 | 73 | 20367 | 357 | 3 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

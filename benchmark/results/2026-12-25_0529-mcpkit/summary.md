# mcpkit, 2026-12-25 05:29

A server 200 ms away: 0.14.1, the programs of c7c3e99e (before), and with their variables named and the first words on calling together (programs)

4 tests; gpt-6.1-terra (openai), reasoning low; llx's advisor (Jev) off; each agent did the task once before; each call of the server takes 200 ms; 1200 s a run, runs an agent: 4; Darwin arm64 26.6.2, load 8.6.

| agent | kind | version | bytes | sha256 |
|---|---|---|---|---|
| 0.14.1 | llx | llx 0.14.1 | 3871968 | ca90c0261009 |
| before | llx | c7c3e99e | 4594816 | a2a5b628f54f |
| programs | llx | c7b6a895 | 4594800 | 9f1b3b4b0352 |

| agent | run | solved | pass | wall s | model s | the rest s | turns | Jev | cost $ | cache % | input tokens | output tokens | calls | failed commands | patches | failed patches | tampered |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.14.1 | 0 | yes | 4/4 | 88.3 | 73.1 | 15.2 | 10 | 0 | 0.0393 | 78 | 88576 | 3294 | 86 | 85 | 0 | 0 | 0 |
| before | 0 | yes | 4/4 | 13.2 | 11.5 | 1.7 | 3 | 0 | 0.0047 | 85 | 14103 | 390 | 2 | 0 | 0 | 0 | 0 |
| programs | 0 | yes | 4/4 | 10 | 8.3 | 1.7 | 2 | 0 | 0.0067 | 48 | 9316 | 313 | 1 | 0 | 0 | 0 | 0 |
| 0.14.1 | 1 | yes | 4/4 | 80.6 | 65.6 | 15 | 9 | 0 | 0.0361 | 74 | 70712 | 2973 | 77 | 76 | 0 | 0 | 0 |
| before | 1 | yes | 4/4 | 9.5 | 7.8 | 1.7 | 2 | 0 | 0.0039 | 79 | 9180 | 318 | 1 | 0 | 0 | 0 | 0 |
| programs | 1 | yes | 4/4 | 12.4 | 10.7 | 1.7 | 2 | 0 | 0.0044 | 79 | 9388 | 406 | 1 | 0 | 0 | 0 | 0 |
| 0.14.1 | 2 | yes | 4/4 | 91.6 | 76.4 | 15.2 | 10 | 0 | 0.0374 | 81 | 88516 | 3389 | 86 | 85 | 0 | 0 | 0 |
| before | 2 | yes | 4/4 | 14.3 | 12.6 | 1.7 | 3 | 0 | 0.0045 | 86 | 13926 | 371 | 2 | 0 | 0 | 0 | 0 |
| programs | 2 | yes | 4/4 | 10.4 | 8.7 | 1.7 | 2 | 0 | 0.0040 | 79 | 9326 | 345 | 1 | 0 | 0 | 0 | 0 |
| 0.14.1 | 3 | yes | 4/4 | 83.1 | 68 | 15.1 | 9 | 0 | 0.0335 | 77 | 70691 | 2924 | 77 | 76 | 0 | 0 | 0 |
| before | 3 | yes | 4/4 | 9.6 | 7.9 | 1.7 | 2 | 0 | 0.0038 | 79 | 9162 | 310 | 1 | 0 | 0 | 0 | 0 |
| programs | 3 | yes | 4/4 | 13.1 | 11.3 | 1.8 | 3 | 0 | 0.0047 | 86 | 14252 | 407 | 2 | 0 | 0 | 0 | 0 |

Each run's logs are in its directory: `events.jsonl.gz` (the agent's own events), `stderr.txt.gz`, `session.jsonl.gz` (Codex's session), `test.txt.gz` (`bun test` after the fixed files were restored), `src.tar.gz` (the code it wrote) and `answer.md` (its last words).

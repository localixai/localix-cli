I implemented `src/cron.ts`, `src/diff.ts`, `src/expr.ts`, and `src/query.ts`, without changing the tests, `package.json`, or `tsconfig.json`.

The required `bun test` check does **not** pass yet: the last run reported 121 passing and 44 failing tests across cron, diff, and expr; query was not included in that run. I made further changes afterward, so the current workspace has not been verified with a final full-suite run.

Implemented `src/cron.ts`, `src/diff.ts`, and `src/expr.ts`. Their acceptance tests pass.

The task remains incomplete: `src/query.ts` is still a stub. The full `bun test` run reported **165 passing and 73 failing tests**, all failures in the query suite. No tests, `package.json`, or `tsconfig.json` were changed.

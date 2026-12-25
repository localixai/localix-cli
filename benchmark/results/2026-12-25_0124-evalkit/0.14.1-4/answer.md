I implemented the cron, diff, expression, and SQL modules, but the acceptance goal is **not complete**: `bun test` does not pass.

The latest targeted run (`bun test test/cron.test.ts test/diff.test.ts`) had 83 passing and 10 failing tests. The earlier full run also showed many failures in `expr.test.ts` and `query.test.ts`; I did not finish correcting them or verify a final full-suite run.

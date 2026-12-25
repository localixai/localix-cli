Implemented cron parsing and scheduling, line-diff generation, and an initial expression evaluator in `src/`. `src/query.ts` is still a stub, and `bun test` does not pass: 92 tests failed.

The expression evaluator also remains incomplete (notably lambdas and builtins), and the diff implementation has not passed verification. The goal is not complete.

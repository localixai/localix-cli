I implemented cron parsing/next-minute search and line-diff generation, but the task is **not complete**: `src/query.ts` still throws “not implemented,” and `src/expr.ts` parses expressions but does not evaluate them. `src/diff.ts` also has incomplete patch/newline handling.

`bun test` ran and failed: 100 passed, 138 failed. The acceptance tests and protected configuration files were not changed.

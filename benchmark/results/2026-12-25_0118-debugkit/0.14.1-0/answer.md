`src/expr.ts` and `src/query.ts` have fixes for expression associativity and deep object equality, plus SQL three-valued `AND`, inclusive `BETWEEN`, and `ORDER BY` output-column indexing.

`bun test` still fails: 33 tests remain, including unified diff/patch failures and additional expression/query failures. The task is not complete.

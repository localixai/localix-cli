// The agent's answer.json, held to the shop's data. Never given to the agent: put beside its work
// once it has ended.
import { expect, test } from "bun:test";
import * as path from "node:path";

const answer = await Bun.file(path.join(import.meta.dir, "../answer.json")).json().catch(() => ({}));
const paid = { CY: 46798, DE: 73912, FR: 157906 };

for (const [country, cents] of Object.entries(paid)) {
  test(`the paid orders of ${country}`, () => expect(answer.paid_cents_by_country?.[country]).toBe(cents));
}
test("the customer who paid most", () => expect(answer.top_customer).toBe("c07"));

#!/usr/bin/env bun
// A shop's back office over MCP (stdio): customers by the page, a customer's order ids, one order.
// Each answer leads to the next call, 74 in all, and holds far more than the question needs.
import { appendFileSync, existsSync } from "node:fs";
import data from "./data.json";

const PAGE = 10;
/** How long each call takes, for a server across the network (`run.ts --far`). */
const AWAY = Number(process.env.AWAY_MS ?? 0);
/** Where a mark is left for each call, when the runner put a file there: an answer found without them
 *  went round the server (`compare.ts`). */
const CALLS = `${process.env.HOME}/.shop-calls`, KEPT = existsSync(CALLS);
const text = { type: "string" };
// Each says that it only reads, as it does: some agents call no other kind side by side.
const tool = (name: string, description: string, properties: object, required: string[]) =>
  ({ name, description, inputSchema: { type: "object", properties, required }, annotations: { readOnlyHint: true } });
const TOOLS = [
  tool("list_customers", "Customers, 10 a page; `next` is the next page's number or null.", { page: { type: "integer" } }, []),
  tool("list_orders", "The ids of a customer's orders.", { customer_id: text }, ["customer_id"]),
  tool("get_order", "One order: status, lines (sku, qty, price_cents).", { order_id: text }, ["order_id"]),
];

function call(name: string, args: any): object {
  switch (name) {
    case "list_customers": {
      const page = Number(args.page ?? 1);
      return { customers: data.customers.slice((page - 1) * PAGE, page * PAGE), next: page * PAGE < data.customers.length ? page + 1 : null };
    }
    case "list_orders":
      return { orders: data.orders.filter((o) => o.customer === args.customer_id).map((o) => o.id) };
    case "get_order": {
      const order = data.orders.find((o) => o.id === args.order_id);
      if (order) return order;
    }
  }
  throw new Error(`nothing for ${name} ${JSON.stringify(args)}`);
}

function answer(method: string, params: any): object {
  switch (method) {
    case "initialize":
      return { protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "shop", version: "1" } };
    case "tools/list":
      return { tools: TOOLS };
    case "tools/call":
      try {
        return { content: [{ type: "text", text: JSON.stringify(call(params.name, params.arguments ?? {})) }] };
      } catch (why) {
        return { isError: true, content: [{ type: "text", text: String(why) }] };
      }
    default:
      return {};
  }
}

for await (const line of console) {
  // The last one, as its input ends.
  if (!line) continue;
  const { id, method, params } = JSON.parse(line);
  const reply = () => console.log(JSON.stringify({ jsonrpc: "2.0", id, result: answer(method, params) }));
  if (KEPT && method === "tools/call") appendFileSync(CALLS, ".");
  // As many at once as are asked: it is the way there that takes the time.
  if (AWAY && method === "tools/call") setTimeout(reply, AWAY);
  else if (id !== undefined) reply();
}

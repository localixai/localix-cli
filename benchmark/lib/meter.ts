// One model for every agent: a door on this machine that an agent's model calls go through on their
// way to OpenRouter. It puts the same model, the same host and the same level of thought into each
// call, keeps the key to itself, and counts what every run asked and got, so no agent is taken at
// its own count.

/** What one run asked of the model and got, by the host's own count. */
export type Spent = {
  requests: number; refused: number; input: number; cached: number; output: number;
  /** The first request's input: what the agent says before any work. */
  first_input: number; model_ms: number;
};

/** Dollars a token, as the host asks them. */
export type Price = { input: number; cached: number; output: number };

export type Through = {
  key: string; model: string; host: string; effort: string;
  /** Given each call once it has ended: whose, when, what was sent, and the host's count of it. */
  each?: (call: Call) => void;
};
export type Call = Pick<Spent, "input" | "cached" | "output"> & { run: string; began: number; ended: number; status: number; body: any };

const UPSTREAM = "https://openrouter.ai/api/v1";
const none = (): Spent => ({ requests: 0, refused: 0, input: 0, cached: 0, output: 0, first_input: 0, model_ms: 0 });

/** What `host` asks for the model, from OpenRouter's public list. */
export async function price(model: string, host: string): Promise<Price> {
  const { data } = await (await fetch(`${UPSTREAM}/models/${model}/endpoints`)).json();
  const found = data?.endpoints?.find((e: any) => e.tag === host);
  if (!found) throw new Error(`${model}: no host ${host}; there are ${data?.endpoints?.map((e: any) => e.tag).join(", ")}`);
  const { prompt, input_cache_read, completion } = found.pricing;
  return { input: Number(prompt), cached: Number(input_cache_read ?? prompt), output: Number(completion) };
}

export const cost = (s: Spent, p: Price) => (s.input - s.cached) * p.input + s.cached * p.cached + s.output * p.output;

/** The body of a call to `path` with the run's model, host and level in it, whatever the agent asked. */
export function same(path: string, body: any, o: Through): any {
  const { reasoning_effort: _, ...asked } = body;
  const given = { ...asked, model: o.model, provider: { only: [o.host], allow_fallbacks: false } };
  if (path === "messages") return { ...given, thinking: { type: "adaptive" }, output_config: { ...body.output_config, effort: o.effort } };
  if (path === "responses") return { ...given, reasoning: { ...body.reasoning, effort: o.effort } };
  return { ...given, reasoning: { effort: o.effort }, usage: { include: true } };
}

/** The tokens an answer says it took, in the words of whichever of the three APIs it speaks. */
export function counted(events: any[]): Pick<Spent, "input" | "cached" | "output"> {
  let usage: any = {};
  for (const e of events) usage = { ...usage, ...(e.message?.usage ?? e.response?.usage ?? e.usage ?? {}) };
  // Anthropic's input leaves out what was read from the cache or written to it.
  const read = usage.cache_read_input_tokens ?? 0, written = usage.cache_creation_input_tokens ?? 0;
  const cached = usage.prompt_tokens_details?.cached_tokens ?? usage.input_tokens_details?.cached_tokens ?? read;
  return {
    input: usage.prompt_tokens ?? (usage.input_tokens ?? 0) + read + written, cached,
    output: usage.completion_tokens ?? usage.output_tokens ?? 0,
  };
}

/** An answer's events: the JSON of each `data:` line of a stream, or the one it is. */
function events(text: string): any[] {
  if (text.startsWith("{")) return [JSON.parse(text)];
  return text.split("\n").filter((l) => l.startsWith("data:") && l.includes("{")).flatMap((l) => {
    try {
      return [JSON.parse(l.slice(5))];
    } catch {
      return []; // The last line of a stream its agent hung up on.
    }
  });
}

/** The door open: each run has an address of its own (`at`), and what it spent (`spent`). */
export function meter(o: Through) {
  const runs = new Map<string, Spent>();
  const of = (run: string) => runs.get(run) ?? runs.set(run, none()).get(run)!;
  const server = Bun.serve({
    hostname: "127.0.0.1", port: 0, idleTimeout: 255,
    async fetch(request) {
      const [run, ...rest] = new URL(request.url).pathname.split("/").filter(Boolean);
      const path = rest.filter((part) => part !== "v1" && part !== "api").join("/");
      if (request.method === "GET") {
        const model = { id: o.model, name: o.model, object: "model", context_length: 1_000_000, supported_parameters: ["tools", "reasoning"] };
        return path === "models" ? Response.json({ data: [model] }) : new Response("nothing here", { status: 404 });
      }
      const asked = await request.json();
      // An estimate, as OpenRouter counts nothing ahead: four characters a token.
      if (path === "messages/count_tokens") return Response.json({ input_tokens: Math.round(JSON.stringify(asked).length / 4) });
      const s = of(run), t0 = performance.now(), body = same(path, asked, o), began = Date.now();
      const answer = await fetch(`${UPSTREAM}/${path}`, {
        method: "POST", headers: { authorization: `Bearer ${o.key}`, "content-type": "application/json" }, body: JSON.stringify(body),
      });
      const [theirs, ours] = answer.body!.tee();
      void new Response(ours).text().catch(() => "").then((text) => {
        s.model_ms += performance.now() - t0;
        const c = counted(answer.ok ? events(text) : []);
        o.each?.({ run, began, ended: Date.now(), status: answer.status, ...c, body });
        if (!answer.ok) return void s.refused++;
        if (!s.requests++) s.first_input = c.input;
        s.input += c.input;
        s.cached += c.cached;
        s.output += c.output;
      });
      return new Response(theirs, { status: answer.status, headers: { "content-type": answer.headers.get("content-type") ?? "application/json" } });
    },
  });
  return {
    at: (run: string) => `http://127.0.0.1:${server.port}/${run}`,
    spent: (run: string) => of(run),
    close: () => server.stop(true),
  };
}

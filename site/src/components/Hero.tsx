import { DOCS, EDITOR_DOCS, INSTALL } from '../links';
import { Film } from '../demo/Film';
import { InstallCommand } from './InstallCommand';
import './Hero.css';

/** The landing, one screen: what llx is on the left, a real run of it on the right. */
export function Hero() {
  return (
    <section className="hero wrap">
      <div className="hero-copy">
        <h1>
          A <span className="hero-chip">lightweight</span>, high-performance coding agent for your
          terminal, editor and CI
        </h1>
        <p className="lede">
          One Rust binary under 4 MB, ready to type in 17 ms with 24 MB at rest, and about 1 MB for each
          more agent. Run <code>llx</code> in a terminal, connect your editor with <code>llx acp</code>, or
          review pull and merge requests in CI with <code>llx exec</code>. Use your own model, a provider
          key or a ChatGPT sign-in.
        </p>
        <InstallCommand tabs={INSTALL} />
        <p className="hero-under">
          macOS and Linux · MIT · <a href={EDITOR_DOCS}>Editor setup</a> · <a href={DOCS}>Docs</a>
        </p>
      </div>
      <figure className="hero-demo">
        <Film src="/demo-llx.cast" label="Two llx sessions. First, /model shows the providers signed in to, OpenAI, Anthropic, Google, OpenRouter with its 300 models, DeepSeek, Moonshot AI and Z.AI, a tab each, and Claude Haiku 5.5 is picked from Anthropic's; its thought shows as it thinks, and its answer, drawn as it writes it, holds a cluster planner: Tab goes into it, the arrows move its slider and the totals follow, Space ticks yearly billing, and its button sends the plan back as the next message. Then the agent fixes a failing test in its sandbox; two questions are answered with steps, tabs, a table and a formula drawn in the terminal; two agents work in parallel and their work is checked; then, from the shell, llx decide answers a question about the diff in under a second and llx exec checks the change as CI would, answering with data" />
      </figure>
    </section>
  );
}

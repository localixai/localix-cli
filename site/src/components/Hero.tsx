import { DOCS, EDITOR_DOCS, INSTALL, onSite } from '../links';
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
          One Rust binary, 3.8&nbsp;MB, and no background daemon. <code>llx</code> is ready to type
          in 9.5&nbsp;ms, with 23&nbsp;MB of memory at rest (measured on 0.12.0), and runs any model
          you pick.
        </p>
        <InstallCommand tabs={INSTALL} />
        <p className="hero-under">
          macOS, Linux, <a href={onSite(`${DOCS}/install#windows`)}>Windows in beta</a> · MIT · <a href={onSite(EDITOR_DOCS)}>Editor setup</a> · <a href={onSite(DOCS)}>Docs</a>
        </p>
      </div>
      <figure className="hero-demo">
        <Film src={onSite('/demo-llx.cast')} label="Two llx sessions. First, /model shows the providers signed in to, OpenAI, Anthropic, Google, OpenRouter with its 300 models, DeepSeek, Moonshot AI and Z.AI, a tab each, and Claude Haiku 5.5 is picked from Anthropic's; its thought shows as it thinks, and its answer, drawn as it writes it, holds a cluster planner: Tab goes into it, the arrows move its slider and the totals follow, Space ticks yearly billing, and its button sends the plan back as the next message. Then the agent fixes a failing test in its sandbox; two questions are answered with steps, tabs, a table and a formula drawn in the terminal; two agents work in parallel and their work is checked; then, from the shell, llx decide answers a question about the diff in under a second and llx exec checks the change as CI would, answering with data" />
      </figure>
    </section>
  );
}

import { DOCS, INSTALL, onSite } from '../links';
import { Film } from '../demo/Film';
import { InstallCommand } from './InstallCommand';
import './Hero.css';

/** What the film shows, for whoever does not see it. */
const SHOWN =
  "Two llx sessions. First, /model shows the providers signed in to, OpenAI, Anthropic, Google, OpenRouter with its 300 models, DeepSeek, Moonshot AI and Z.AI, a tab each, and Claude Haiku 5.5 is picked from Anthropic's; its thought shows as it thinks, and its answer, drawn as it writes it, holds a cluster planner: Tab goes into it, the arrows move its slider and the totals follow, Space ticks yearly billing, and its button sends the plan back as the next message. Then the agent fixes a failing test in its sandbox; two questions are answered with steps, tabs, a table and a formula drawn in the terminal; two agents work in parallel and their work is checked; then, from the shell, llx decide answers a question about the diff in under a second and llx exec checks the change as CI would, answering with data";

/** What llx is in its line, how to have it, and a real run of it as large as the page. */
export function Hero() {
  return (
    <section className="hero wrap">
      <h1>A lightweight, high-performance coding agent for your terminal, editor and CI</h1>
      <div className="hero-row">
        <p className="lede">
          One program of about 5&nbsp;MB, any model you pick, and no service left running.
        </p>
        <div className="hero-have">
          <InstallCommand tabs={INSTALL} />
          <p className="hero-under">
            macOS and Linux, <a href={onSite(`${DOCS}/install#windows`)}>Windows in beta</a>. Free, MIT.
          </p>
        </div>
      </div>
      <figure className="hero-demo">
        <Film src={onSite('/demo-llx.cast')} label={SHOWN} />
      </figure>
    </section>
  );
}

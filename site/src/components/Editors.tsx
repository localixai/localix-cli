import { EDITOR_DOCS } from '../links';
import './Editors.css';

const CLIENTS = [
  ['Zed', 'Add a custom external agent.', 'zed'],
  ['VS Code', 'Connect through the ACP Client extension.', 'vs-code'],
  ['Any ACP client', 'Configure a stdio agent, or try it with acpx.', 'check-the-connection-without-an-editor'],
] as const;

export function Editors() {
  return (
    <section className="editor-setup wrap" aria-labelledby="editor-title">
      <div className="editor-intro">
        <p className="editor-kicker">Agent Client Protocol · v1 + v2</p>
        <h2 id="editor-title">The same agent in your editor</h2>
        <p>
          Your editor starts <code>llx acp</code> in the project it has open and signs you in from
          the thread. Switch mode, model and reasoning there, and watch the agents llx starts as
          their own sessions. No background service to install.
        </p>
        <dl className="editor-command">
          <div><dt>Command</dt><dd><code>llx</code></dd></div>
          <div><dt>Arguments</dt><dd><code>acp</code></dd></div>
        </dl>
      </div>
      <ul className="editor-clients">
        {CLIENTS.map(([name, detail, section]) => (
          <li key={section}>
            <a href={`${EDITOR_DOCS}#${section}`}>
              <span><strong>{name}</strong><small>{detail}</small></span>
              <span aria-hidden="true">↗</span>
            </a>
          </li>
        ))}
      </ul>
    </section>
  );
}

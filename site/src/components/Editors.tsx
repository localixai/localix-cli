import { EDITOR_DOCS, onSite } from '../links';
import './Editors.css';

/** Where llx was run by us, with the steps written down (docs/editors.md). */
const TRIED = [
  { name: 'Zed', href: `${EDITOR_DOCS}#zed` },
  { name: 'VS Code', href: `${EDITOR_DOCS}#vs-code` },
  { name: 'Neovim', href: `${EDITOR_DOCS}#neovim` },
  { name: 'Emacs', href: `${EDITOR_DOCS}#emacs` },
];
/** What starts an ACP agent by its command, to its own page on that. One we come to run moves up. */
const TAKES = [
  { name: 'JetBrains', href: 'https://www.jetbrains.com/help/ai-assistant/acp.html' },
  { name: 'T3 Code', href: 'https://github.com/pingdotgg/t3code/blob/main/docs/user/providers-acp.md' },
  { name: 'Sublime Text', href: 'https://github.com/debjan/sublime-acp' },
  { name: 'Qt Creator', href: 'https://doc.qt.io/qtcreator/creator-how-to-use-acp-client.html' },
  { name: 'Obsidian', href: 'https://github.com/localixai/localix-code/tree/main/apps/obsidian' },
];

const GAINS = [
  { name: 'Your own window', text: 'The chat, the changes and the questions are your editor’s. There is no new app to learn.' },
  { name: 'One setup', text: 'Sign in once. The model, the modes and the rules are the ones you have in the terminal.' },
  { name: 'Room to move', text: 'ACP is an open protocol: change the editor and keep the agent, or the other way round.' },
];

/** The editors that run llx over the Agent Client Protocol, and what that gives. */
export function Editors() {
  return (
    <section className="editors wrap" aria-labelledby="editors-title">
      <header>
        <h2 id="editors-title">Stay in your editor</h2>
        <p>
          llx speaks the <a href="https://agentclientprotocol.com">Agent Client Protocol</a>. An editor that does too
          runs it as its own agent: the command is <code>llx</code>, the argument <code>acp</code>.
        </p>
      </header>
      <ul className="editors-names">
        {TRIED.map(({ name, href }) => (
          <li key={name}><a href={onSite(href)}>{name}</a></li>
        ))}
        {TAKES.map(({ name, href }) => (
          <li key={name} className="editors-takes"><a href={href}>{name}</a></li>
        ))}
      </ul>
      <p className="editors-key">
        In the first four we have run it, and the steps are written down. Obsidian has our own plugin, Localix Code.
        The others start an agent by its command; we have not tried llx there yet. <a href="https://agentclientprotocol.com/get-started/clients">Every ACP client</a>
      </p>
      <dl>
        {GAINS.map(({ name, text }) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>{text}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

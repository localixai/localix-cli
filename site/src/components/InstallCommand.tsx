import { useEffect, useRef, useState } from 'react';
import { track } from '../analytics';
import { Tokens } from './Code';
import { shellLine } from './highlight';
import { Check, Copy } from './icons';
import './InstallCommand.css';

/** The install command as one block with one Copy, in the ghost-button measure of the hero; a
 *  tab row only when there are several ways in. */
export function InstallCommand({ tabs }: { tabs: readonly (readonly [string, string])[] }) {
  const [shown, setShown] = useState(0);
  const command = tabs[shown]?.[1] ?? '';
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(command);
      setCopied(true);
      track('install_copied', { method: tabs[shown]?.[0] ?? '' });
    } catch {
      return;
    }
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 1600);
  };

  return (
    <div className="install-box">
      {tabs.length > 1 && (
        <div className="install-tabs" role="tablist">
          {tabs.map(([name], at) => (
            <button
              key={name}
              type="button"
              role="tab"
              aria-selected={at === shown}
              className={at === shown ? 'on' : undefined}
              onClick={() => {
                setShown(at);
                setCopied(false);
              }}
            >
              {name}
            </button>
          ))}
        </div>
      )}
      <div className="install">
        {/* Every way's line in one grid cell, the others hidden: the frame keeps the longest
            one's width, so switching tabs never moves it. */}
        <code>
          {tabs.map(([name, line], at) => (
            <span
              key={name}
              className={at === shown ? 'install-line' : 'install-line away'}
              aria-hidden={at !== shown}
            >
              <span className="tk-prompt" aria-hidden="true">$ </span>
              <Tokens line={shellLine(line, false)} />
            </span>
          ))}
        </code>
        <button type="button" className="install-copy" onClick={copy} aria-label="Copy the install command">
          {copied ? <Check /> : <Copy />}
          <span>{copied ? 'Copied' : 'Copy'}</span>
        </button>
      </div>
    </div>
  );
}

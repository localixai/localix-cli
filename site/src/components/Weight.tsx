import { type CSSProperties, useEffect, useRef } from 'react';
import { GITHUB } from '../links';
import './Weight.css';

/** benchmark/weight/2026-12-21.json: the milliseconds until one can type, the memory at rest and
 *  the size on disk, the median of ten launches with no model call. */
const AGENTS = [
  { name: 'llx', ms: 9.5, memory: '23 MB', disk: '3.8 MB' },
  { name: 'Codex CLI', ms: 68, memory: '74 MB*', disk: '385 MB' },
  { name: 'jcode', ms: 154, memory: '98 MB', disk: '182 MB' },
  { name: 'Claude Code', ms: 180, memory: '187 MB', disk: '337 MB' },
  { name: 'pi', ms: 193, memory: '185 MB', disk: '125 MB' },
  { name: 'Copilot CLI', ms: 461, memory: '325 MB', disk: '192 MB' },
  { name: 'OpenCode', ms: 2159, memory: '873 MB', disk: '361 MB' },
];
const LONGEST = Math.max(...AGENTS.map(({ ms }) => ms));

/** How light it is, beside the others, on one scale: each bar is as long as its start takes. */
export function Weight() {
  const table = useRef<HTMLTableElement>(null);
  // Each bar grows for the very time it stands for, once it is seen; with no script they stand.
  useEffect(() => {
    const node = table.current;
    if (!node || node.getBoundingClientRect().top < window.innerHeight) return;
    node.dataset['race'] = 'wait';
    const seen = new IntersectionObserver(
      ([entry]) => {
        if (!entry?.isIntersecting) return;
        seen.disconnect();
        node.dataset['race'] = 'run';
      },
      { threshold: 0.4 },
    );
    seen.observe(node);
    return () => seen.disconnect();
  }, []);
  return (
    <section className="weight wrap" aria-labelledby="weight-title">
      <header>
        <h2 id="weight-title">Ready before you are</h2>
        <p>
          Time from Enter until you can type. Each bar grows for exactly as long as that agent takes to start.
        </p>
      </header>
      <table ref={table}>
        <thead>
          <tr>
            <th scope="col">Agent</th>
            <th scope="col"><span className="weight-start">Start</span></th>
            <th scope="col">Memory</th>
            <th scope="col">On disk</th>
          </tr>
        </thead>
        <tbody>
          {AGENTS.map(({ name, ms, memory, disk }) => (
            <tr key={name}>
              <th scope="row">{name}</th>
              <td>
                <span className="weight-bar" style={{ '--share': ms / LONGEST, '--ms': `${ms}ms` } as CSSProperties} />
                <span>{ms.toLocaleString('en-US')} ms</span>
              </td>
              <td>{memory}</td>
              <td>{disk}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="weight-note">
        llx 0.12.0 and the others as released on 2026-12-21, on an Apple M5: the median of ten launches, no model called.{' '}
        <span className="weight-star">* Its own server beside it is not counted. </span>
        A smaller agent, not shown, starts faster still.{' '}
        <a href={`${GITHUB}/tree/main/benchmark/weight`}>Versions and script</a>
      </p>
    </section>
  );
}

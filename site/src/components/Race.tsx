import { type CSSProperties, type ReactNode, useEffect, useRef } from 'react';
import './Race.css';

type Props = {
  /** Its class and the ids in it. */
  id: string;
  title: string;
  lead: ReactNode;
  /** The heads over the bars and over each column past them. */
  bars: string;
  columns: readonly string[];
  /** The quickest first: what each took, and what stands in the further columns. */
  agents: readonly { name: string; ms: number; more: readonly string[] }[];
  said: (ms: number) => string;
  /** How many times faster than the agents the bars grow. */
  sped?: number;
  /** The note under it. */
  children: ReactNode;
};

/** The agents on one scale: each bar is as long as the time it stands for. */
export function Race({ id, title, lead, bars, columns, agents, said, sped = 1, children }: Props) {
  const table = useRef<HTMLTableElement>(null);
  const longest = Math.max(...agents.map(({ ms }) => ms));
  // Each bar grows for its time once the table is seen; with no script they stand.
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
    <section className={`race race-${id} wrap`} aria-labelledby={`${id}-title`}>
      <header>
        <h2 id={`${id}-title`}>{title}</h2>
        <p>{lead}</p>
      </header>
      <table ref={table}>
        <thead>
          <tr>
            <th scope="col">Agent</th>
            <th scope="col"><span className="race-start">{bars}</span></th>
            {columns.map((column) => <th scope="col" key={column}>{column}</th>)}
          </tr>
        </thead>
        <tbody>
          {agents.map(({ name, ms, more }) => (
            <tr key={name}>
              <th scope="row">{name}</th>
              <td>
                <span className="race-bar" style={{ '--share': ms / longest, '--ms': `${Math.round((ms / sped) * 10) / 10}ms` } as CSSProperties} />
                <span>{said(ms)}</span>
              </td>
              {more.map((value, i) => <td key={columns[i]}>{value}</td>)}
            </tr>
          ))}
        </tbody>
      </table>
      <p className="race-note">{children}</p>
    </section>
  );
}

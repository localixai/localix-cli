export const SITE = 'https://localix.ai/cli';
export const BASE = new URL(SITE).pathname.replace(/\/+$/, '');
export function onSite(href: string): string {
  if (!href.startsWith('/') || href.startsWith('//')) return href;
  if (BASE && (href === BASE || href.startsWith(`${BASE}/`))) return href;
  return `${BASE}${href}`;
}
/** Who makes llx: the lab's page of everything it makes, signed first in the footer. */
export const MAKER = { label: 'Localix Lab', href: 'https://localix.ai' } as const;
export const GITHUB = 'https://github.com/localixai/localix-cli';
/** Where a visitor can pay toward the lab's work: a cup in the bar and a link in the footer. */
export const SUPPORT = { label: 'Buy us a coffee', href: 'https://buymeacoffee.com/localix' } as const;
/** Standard sibling links shown in the footer ecosystem strip on every Localix site. */
export const ECOSYSTEM = [
  { label: 'Code', href: 'https://localix.ai/code' },
  { label: 'Twin', href: 'https://localix.ai/twin' },
  { label: 'Plugins', href: 'https://github.com/localixai/plugins' },
  { label: 'flowdown', href: 'https://localix.ai/flowdown' },
  { label: 'flowschema', href: 'https://github.com/localixai/flowschema' },
  { label: 'flowapi', href: 'https://github.com/localixai/flowapi' },
  { label: 'Grammar', href: 'https://github.com/localixai/localix-grammar' },
  { label: 'Privacy', href: 'https://localix.ai/privacy' },
  { label: 'X', href: 'https://x.com/localixai' },
] as const;
/** The docs, on this site: each page prerendered from the repository's markdown (src/docs/). */
export const DOCS = '/docs';
export const EDITOR_DOCS = `${DOCS}/editors`;
/** The CI guide and its ready-made workflows. */
export const CI_DOCS = `${DOCS}/ci`;
export const EXAMPLES_DOCS = `${DOCS}/examples`;
/** How another agent calls llx from its shell. */
export const AGENTS_DOCS = `${DOCS}/agents`;
/** The install: one tab per way in (a tab row shows only with several). */
export const INSTALL = [
  ['curl', 'curl -fsSL https://llx.sh/install | sh'],
  ['npm', 'npm i -g @localix-ai/llx'],
] as const;

/** Usage statistics: Google Analytics 4, loaded only after a visitor's yes on a small card
 *  (src/analytics/). `ga4` is the web stream's measurement id (`G-…`; a malformed one fails the
 *  build), `notice` the card's one sentence, `privacy` the page that says what is collected.
 *  Undefined: no card, no "Cookie settings" in the footer, no tag. */
export const ANALYTICS: { ga4: string; notice: string; privacy?: string } | undefined = {
  ga4: 'G-Q8WCW7ZLDD',
  notice: 'We count visits with Google Analytics, only with your yes, to see which pages help.',
  privacy: 'https://localix.ai/privacy',
};

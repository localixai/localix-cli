import { OPEN } from '../analytics/card';
import { measurementId } from '../analytics';
import { DOCS, ECOSYSTEM, GITHUB, MAKER, SITE, SUPPORT, onSite } from '../links';
import { Coffee } from './icons';
import './Footer.css';

const clean = (url: string) => url.replace(/\/+$/, '');

/** Under every page: product row and standard Localix Lab ecosystem strip. */
export function Footer() {
  const here = clean(SITE);
  return (
    <footer className="foot wrap">
      <div className="foot-row">
        <span>
          <a className="foot-maker" href={MAKER.href}>
            {MAKER.label}
          </a>
          MIT-licensed
        </span>
        <nav aria-label="Footer">
          <a href={onSite(DOCS)}>Docs</a>
          <a href={GITHUB}>GitHub</a>
          <a href={`${GITHUB}/blob/main/MODELS.md`}>Models</a>
          <a href={`${GITHUB}/blob/main/CHANGELOG.md`}>Changelog</a>
          <a className="foot-support" href={SUPPORT.href}>
            <Coffee />
            {SUPPORT.label}
          </a>
          {measurementId() && (
            <button type="button" className="foot-consent" {...{ [OPEN]: '' }}>
              Cookie settings
            </button>
          )}
        </nav>
      </div>
      <div className="foot-eco">
        <nav aria-label="Localix Lab">
          {ECOSYSTEM.map((link) => (
            <a key={link.href} href={link.href} aria-current={clean(link.href) === here ? 'page' : undefined}>
              {link.label}
            </a>
          ))}
        </nav>
      </div>
    </footer>
  );
}

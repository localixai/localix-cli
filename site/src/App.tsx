import { Editors } from './components/Editors';
import { Footer } from './components/Footer';
import { Hero } from './components/Hero';
import { More } from './components/More';
import { Nav } from './components/Nav';
import { Ways } from './components/Ways';
import { Weight } from './components/Weight';

export function App() {
  return (
    <>
      <Nav />
      <main id="main">
        <Hero />
        <Ways />
        <Editors />
        <Weight />
        <More />
      </main>
      <Footer />
    </>
  );
}

import Link from 'next/link';
import { Cover } from '@/components/ui/cover';
import { MacbookScroll } from '@/components/ui/macbook-scroll';

export function Hero() {
  return (
    <section aria-labelledby="hero-title" className="launch">
      <MacbookScroll
        src="/product/dashboard.webp"
        alt="Hoplet dashboard with five running apps, CPU, memory and disk use, and an hour of usage charts. Sample data."
        title={
          <div className="launch-copy">
            <h1 id="hero-title">
              Deploy to your own server, <Cover>light and fast</Cover>
            </h1>
            <p>
              Push to Git or run <code>hoplet up</code>. Hoplet builds your app, sets up HTTPS and
              keeps it running. Hoplet itself starts at about 17 MB of memory.
            </p>
            <div className="launch-actions">
              <Link href="/download/">Get Hoplet</Link>
              <Link href="/docs/quickstart/">Read the quickstart</Link>
            </div>
          </div>
        }
      />
    </section>
  );
}

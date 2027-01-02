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
              Give Hoplet a Git repository or a folder on your laptop. It builds your app, runs it on your server and sets up HTTPS for your domain.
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

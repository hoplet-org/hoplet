import Link from 'next/link';
import { ServerPlot } from './server-plot';

export function Hero() {
  return (
    <section aria-labelledby="hero-title" className="launch">
      <h1 id="hero-title">Deploy on your own server without giving up half its RAM.</h1>
      <div className="launch-intro">
        <p>
          Push to Git or run <code>hoplet up</code>. Hoplet builds your app, sets up HTTPS and keeps it running. Every
          feature is free.
        </p>
        <div className="launch-actions">
          <Link href="/download/">Get Hoplet</Link>
          <Link href="/docs/quickstart/">Read the quickstart</Link>
        </div>
      </div>
      <ServerPlot />
    </section>
  );
}

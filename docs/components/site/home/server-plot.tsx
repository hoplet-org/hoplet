'use client';

import { useState, type CSSProperties } from 'react';
import { HopletMark } from '@/components/hoplet-mark';

/** Measured for rig-server after startup: docs/performance-optimization-2026-11-24.md */
const HOPLET_MB = 16.9;
const sizes = [1, 2, 4] as const;
const apps = [
  { name: 'Postgres', mb: 256 },
  { name: 'API', mb: 128 },
  { name: 'Site', mb: 64 },
];
/** App block height as a share of the plot. Shorter on bigger servers so names still fit. */
const heights = { 1: 0.6, 2: 0.44, 4: 0.32 };

/** One server's memory as a plot of land. Every area is drawn to scale. */
export function ServerPlot() {
  const [gb, setGb] = useState<(typeof sizes)[number]>(1);
  const total = gb * 1024;
  const left = total - HOPLET_MB - apps.reduce((sum, app) => sum + app.mb, 0);

  return (
    <figure className="plot-figure">
      <div className="plot-head">
        <figcaption>
          <strong>A {gb} GB server, drawn to scale.</strong> Hoplet is the white square.
        </figcaption>
        <div role="group" aria-label="Server memory" className="plot-sizes">
          {sizes.map((size) => (
            <button key={size} type="button" aria-pressed={gb === size} onClick={() => setGb(size)}>
              {size} GB
            </button>
          ))}
        </div>
      </div>
      <div className="plot" style={{ '--share': HOPLET_MB / total, '--height': heights[gb] } as CSSProperties}>
        <div className="plot-hoplet" aria-hidden="true">
          <HopletMark />
        </div>
        <ul className="plot-apps" aria-label="Example apps">
          {apps.map((app) => (
            <li key={app.name} style={{ '--app': app.mb / total } as CSSProperties}>
              <span>
                {app.name} <small>{app.mb} MB</small>
              </span>
            </li>
          ))}
        </ul>
      </div>
      <p className="plot-note" aria-live="polite">
        About {Math.round(left / 10) * 10} MB is left after Hoplet and these three example apps. Linux, Caddy and your
        container engine share it.{' '}
        <a href="https://github.com/ksaurav24/hoplet/blob/main/docs/performance-optimization-2026-11-24.md">
          rig-server measured {HOPLET_MB} MiB after startup
        </a>
        , and it uses more while it works.
      </p>
    </figure>
  );
}

import { ImageResponse } from 'next/og';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { site } from '@/lib/site';

export const dynamic = 'force-static';
export const alt = site.title;
export const size = { width: 1200, height: 630 };
export const contentType = 'image/png';

const font = readFileSync(join(process.cwd(), 'assets/schibsted-grotesk-750.woff'));
const mark = `data:image/svg+xml;base64,${readFileSync(join(process.cwd(), 'public/brand/hoplet-mark-inverse.svg')).toString('base64')}`;

/** The home page's idea: a server drawn to scale, with Hoplet on its small white square. */
export default function OpengraphImage() {
  return new ImageResponse(
    (
      <div
        style={{
          width: '100%',
          height: '100%',
          display: 'flex',
          position: 'relative',
          background: '#000',
          color: '#fff',
          fontFamily: 'Schibsted Grotesk',
        }}
      >
        <div style={{ position: 'absolute', left: 64, top: 56, width: 1000, fontSize: 84, lineHeight: 1, letterSpacing: '-0.04em' }}>
          {site.tagline}
        </div>
        <div style={{ position: 'absolute', left: 0, bottom: 0, width: 1200, height: 230, background: '#1a1a1a' }} />
        <div style={{ position: 'absolute', left: 64, bottom: 0, width: 82, height: 82, background: '#fff' }} />
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img src={mark} alt="" width={113} height={59} style={{ position: 'absolute', left: 50, bottom: 81 }} />
        <div style={{ position: 'absolute', right: 64, bottom: 40, fontSize: 60, letterSpacing: '-0.045em' }}>hoplet</div>
      </div>
    ),
    { ...size, fonts: [{ name: 'Schibsted Grotesk', data: font, weight: 700, style: 'normal' }] },
  );
}

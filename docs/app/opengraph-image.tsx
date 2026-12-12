import { ImageResponse } from 'next/og';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export const dynamic = 'force-static';
export const alt = 'Rig: handle your services from here';
export const size = { width: 1200, height: 630 };
export const contentType = 'image/png';

const font = (w: number) =>
  readFileSync(join(process.cwd(), 'node_modules/@fontsource/barlow/files', `barlow-latin-${w}-normal.woff`));

export default function OpengraphImage() {
  return new ImageResponse(
    (
      <div
        style={{
          width: '100%',
          height: '100%',
          display: 'flex',
          flexDirection: 'column',
          justifyContent: 'space-between',
          background: '#12151c',
          color: '#edf1f6',
          padding: '72px 80px',
          fontFamily: 'Barlow',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 18 }}>
          <svg width="44" height="44" viewBox="0 0 8 8">
            <path d="M0 0H8V1H1V8H0Z" fill="#edf1f6" />
            <rect x="2" y="2" width="2" height="2" fill="#c45d86" />
          </svg>
          <span style={{ fontSize: 52, fontWeight: 600, letterSpacing: '-0.01em' }}>rig</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 24 }}>
          <div style={{ fontSize: 96, fontWeight: 600, lineHeight: 0.98, letterSpacing: '-0.03em', maxWidth: 980 }}>
            Handle your services from here.
          </div>
          <div style={{ fontSize: 30, color: '#b4bccb', fontWeight: 600 }}>
            Self-hosted deploys for your own Linux servers.
          </div>
        </div>
        <div style={{ display: 'flex', height: 6, width: 120, background: '#c45d86' }} />
      </div>
    ),
    {
      ...size,
      fonts: [{ name: 'Barlow', data: font(600), weight: 600, style: 'normal' }],
    },
  );
}

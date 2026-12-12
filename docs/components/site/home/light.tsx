import { Lede, Section, SectionTitle } from './section';

const parts = [
  { name: 'rig-server', note: 'One Rust binary: API, dashboard, builds, scheduler.' },
  { name: 'SQLite', note: 'In the same process. No database server to feed.' },
  { name: 'Caddy', note: 'Domains and HTTPS certificates, renewed for you.' },
];

export function Light() {
  return (
    <div className="border-y border-basalt-700 bg-basalt-950">
      <Section labelledBy="light-title" className="py-28 sm:py-36">
        <div className="grid gap-14 lg:grid-cols-2 lg:items-center lg:gap-20">
          {/* the frame: Rig is the hairline, your apps fill the box */}
          <figure className="order-2 lg:order-1">
            <div className="relative aspect-[5/4] w-full max-w-[520px]">
              <svg viewBox="0 0 500 400" className="absolute inset-0 size-full" aria-hidden>
                <path d="M1 1H120M1 1V120" className="stroke-porcelain" strokeWidth="2" fill="none" />
                <path d="M499 1H380M499 1V120" className="stroke-basalt-600" strokeWidth="1" fill="none" />
                <path d="M1 399H120M1 399V280" className="stroke-basalt-600" strokeWidth="1" fill="none" />
                <path d="M499 399H380M499 399V280" className="stroke-basalt-600" strokeWidth="1" fill="none" />
              </svg>
              <div className="absolute inset-[14px] grid grid-cols-6 grid-rows-[auto_1fr_1fr] gap-[6px]">
                <div className="col-span-6 flex h-6 items-center rounded-[3px] bg-mulberry px-2.5 font-mono text-[11px] font-medium text-basalt-950">
                  Rig
                </div>
                <Block className="col-span-3 row-span-1" label="web" />
                <Block className="col-span-3 row-span-1" label="api" />
                <Block className="col-span-2" label="db" tone="indigo" />
                <Block className="col-span-2" label="worker" />
                <Block className="col-span-2" label="your next app" dashed />
              </div>
            </div>
            <figcaption className="mt-5 max-w-[46ch] text-[13px] leading-relaxed text-mist-400">
              Illustrative. The band at the top is Rig. Everything under it is left for your apps.
            </figcaption>
          </figure>

          <div className="order-1 flex flex-col gap-6 lg:order-2">
            <SectionTitle id="light-title">Small on purpose, so a 1 GB server still has room for your work.</SectionTitle>
            <Lede>
              Rig doesn’t bring its own Postgres, Redis or Node runtime. The whole control plane is three pieces, and
              local builds can run on your laptop instead of the server.
            </Lede>
            <dl className="mt-2 divide-y divide-basalt-700 border-y border-basalt-700">
              {parts.map((p) => (
                <div key={p.name} className="grid grid-cols-[120px_1fr] gap-4 py-4">
                  <dt className="font-mono text-[13px] text-porcelain">{p.name}</dt>
                  <dd className="text-[15px] leading-relaxed text-mist-300">{p.note}</dd>
                </div>
              ))}
            </dl>
            <p className="text-[14px] text-mist-400">
              Runs with rootless Podman or Docker. Needs 1 GB of RAM and 10 GB of disk.
            </p>
          </div>
        </div>
      </Section>
    </div>
  );
}

function Block({
  className,
  label,
  tone,
  dashed,
}: {
  className?: string;
  label: string;
  tone?: 'indigo';
  dashed?: boolean;
}) {
  return (
    <div
      className={[
        'flex items-end rounded-[4px] p-3 font-mono text-[12px]',
        dashed
          ? 'border border-dashed border-basalt-600 text-mist-400'
          : tone === 'indigo'
            ? 'bg-indigo/25 text-indigo-soft'
            : 'bg-basalt-800 text-mist-300',
        className,
      ].join(' ')}
    >
      {label}
    </div>
  );
}

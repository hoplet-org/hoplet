import type { Metadata } from 'next';
import { Fragment } from 'react';
import { loadChangelog, type Inline } from '@/lib/changelog';
import { site } from '@/lib/site';

export const metadata: Metadata = {
  title: 'Changelog',
  description: 'What changed in each Rig release.',
  alternates: { canonical: '/changelog/' },
};

function Runs({ parts }: { parts: Inline[] }) {
  return (
    <>
      {parts.map((p, i) => {
        if (p.kind === 'code')
          return (
            <code
              key={i}
              className="mx-0.5 rounded border border-basalt-700 bg-basalt-850 px-1.5 py-px font-mono text-[0.86em] text-porcelain break-words [overflow-wrap:anywhere]"
            >
              {p.text}
            </code>
          );
        if (p.kind === 'strong')
          return (
            <strong key={i} className="font-semibold text-porcelain">
              {p.text}
            </strong>
          );
        if (p.kind === 'link')
          return (
            <a
              key={i}
              href={p.href}
              className="rounded-sm text-porcelain underline underline-offset-4 [overflow-wrap:anywhere] hover:text-mulberry-soft focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft"
            >
              {p.text}
            </a>
          );
        return <Fragment key={i}>{p.text}</Fragment>;
      })}
    </>
  );
}

export default function ChangelogPage() {
  const releases = loadChangelog();
  return (
    <div className="mx-auto w-full max-w-[1200px] px-5 py-10 sm:px-8 sm:py-20">
      <header className="flex max-w-[720px] flex-col gap-5">
        <h1 className="font-display text-[clamp(2.5rem,6vw,4rem)] leading-[1] font-semibold tracking-[-0.025em] text-porcelain">
          Changelog
        </h1>
        <p className="text-[17px] leading-relaxed text-mist-300">
          Release notes come from{' '}
          <a
            href={`${site.repository}/blob/main/CHANGELOG.md`}
            className="rounded-sm text-porcelain underline underline-offset-4 hover:text-mulberry-soft focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft"
          >
            CHANGELOG.md
          </a>
          {' '}in the repository. Historical entries preserve the counts recorded when each entry was written; see the{' '}
          <a
            href="/docs/"
            className="rounded-sm text-porcelain underline underline-offset-4 hover:text-mulberry-soft focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft"
          >
            documentation
          </a>
          {' '}for current totals.
        </p>
      </header>

      <div className="mt-9 sm:mt-14 flex flex-col">
        {releases.map((r) => (
          <article
            key={r.id}
            id={r.id}
            aria-labelledby={`${r.id}-title`}
            className="grid grid-cols-[minmax(0,1fr)] gap-6 border-t border-basalt-700 py-8 md:py-12 md:grid-cols-[200px_minmax(0,1fr)] md:gap-12"
          >
            <div className="flex min-w-0 flex-col gap-2 md:sticky md:top-24 md:self-start">
              <h2 id={`${r.id}-title`} className="font-display text-[26px] leading-none font-semibold text-porcelain tabular-nums">
                {r.version}
              </h2>
            </div>
            <div className="flex min-w-0 max-w-[58ch] flex-col">
              {r.note && <p className="mb-6 min-w-0 text-[16px] text-mist-300 [overflow-wrap:break-word]">{r.note}</p>}
              {r.blocks.map((b, i) => {
                if (b.kind === 'h3')
                  return (
                    <h3 key={i} className="mt-6 mb-2 font-sans text-[13px] font-semibold text-mist-300 first:mt-0">
                      {b.text}
                    </h3>
                  );
                if (b.kind === 'h4')
                  return (
                    <h4 key={i} className="mt-7 mb-3 min-w-0 font-display text-[19px] font-semibold text-porcelain [overflow-wrap:break-word]">
                      <Runs parts={[...b.text.matchAll(/`([^`]+)`|([^`]+)/g)].map((m) => (m[1] ? { kind: 'code' as const, text: m[1] } : { kind: 'text' as const, text: m[2] }))} />
                    </h4>
                  );
                if (b.kind === 'p')
                  return (
                    <p key={i} className="my-3 min-w-0 text-[15px] leading-relaxed text-mist-300 [overflow-wrap:break-word]">
                      <Runs parts={b.parts} />
                    </p>
                  );
                return (
                  <ul key={i} className="flex min-w-0 flex-col gap-2.5">
                    {b.items.map((it, j) => (
                      <li key={j} className="relative min-w-0 pl-5 text-[15px] leading-relaxed text-mist-300 [overflow-wrap:break-word]">
                        <span aria-hidden="true" className="absolute top-[0.7em] left-0 size-1.5 bg-basalt-600" />
                        <Runs parts={it} />
                      </li>
                    ))}
                  </ul>
                );
              })}
            </div>
          </article>
        ))}
      </div>
    </div>
  );
}

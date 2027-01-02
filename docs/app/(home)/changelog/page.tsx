import { pageMetadata } from '@/lib/page-metadata';
import type { Metadata } from 'next';
import { Fragment } from 'react';
import { Timeline } from '@/components/ui/timeline';
import { loadChangelog, type Block, type Inline, type Release } from '@/lib/changelog';
import { site } from '@/lib/site';

export const metadata: Metadata = pageMetadata(
  'Hoplet release notes',
  'Explore Hoplet releases, new features, bug fixes and upgrade notes for the server, desktop app and CLI.',
  '/changelog/',
);

function Runs({ parts }: { parts: Inline[] }) {
  return (
    <>
      {parts.map((p, i) => {
        if (p.kind === 'code')
          return (
            <code
              key={i}
              className="mx-0.5 rounded border border-ink-700 bg-ink-850 px-1.5 py-px font-mono text-[0.86em] text-paper break-words [overflow-wrap:anywhere]"
            >
              {p.text}
            </code>
          );
        if (p.kind === 'strong')
          return (
            <strong key={i} className="font-semibold text-paper">
              {p.text}
            </strong>
          );
        if (p.kind === 'link')
          return (
            <a
              key={i}
              href={p.href}
              className="rounded-sm text-paper underline underline-offset-4 [overflow-wrap:anywhere] hover:text-paper focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
            >
              {p.text}
            </a>
          );
        return <Fragment key={i}>{p.text}</Fragment>;
      })}
    </>
  );
}

/** Turns each heading in a release into a stop on the timeline. */
function timelineEntries(release: Release) {
  const groups: { title: string; blocks: Block[] }[] = [];
  for (const block of release.blocks) {
    if (block.kind === 'h3' || block.kind === 'h4') {
      const last = groups.at(-1);
      // "Added" followed straight away by "Server" is one stop, not two.
      if (last && last.blocks.length === 0) groups.pop();
      groups.push({ title: block.text.replace(/\s*\(`[^`]+`\)/, '').replaceAll('`', ''), blocks: [] });
    } else {
      if (groups.length === 0) groups.push({ title: 'Notes', blocks: [] });
      groups.at(-1)!.blocks.push(block);
    }
  }
  return groups.map(({ title, blocks }, i) => ({ id: `${release.id}-${i}`, title, content: <Blocks blocks={blocks} /> }));
}

function Blocks({ blocks }: { blocks: Block[] }) {
  return blocks.map((b, i) => {
    if (b.kind === 'p')
      return (
        <p key={i} className="my-3 text-[15.5px] leading-relaxed text-ash-300 [overflow-wrap:break-word]">
          <Runs parts={b.parts} />
        </p>
      );
    if (b.kind === 'ul')
      return (
        <ul key={i} className="flex flex-col gap-3.5">
          {b.items.map((it, j) => (
            <li key={j} className="relative pl-5 text-[15.5px] leading-relaxed text-ash-300 [overflow-wrap:break-word]">
              <span aria-hidden="true" className="absolute top-[0.65em] left-0 size-1.5 rounded-full bg-ink-600" />
              <Runs parts={it} />
            </li>
          ))}
        </ul>
      );
    return null;
  });
}

export default function ChangelogPage() {
  const releases = loadChangelog();
  return (
    <div className="mx-auto w-full max-w-[1200px] px-5 py-10 sm:px-8 sm:py-20">
      <header className="flex max-w-[720px] flex-col gap-5">
        <h1 className="font-display text-[clamp(2.5rem,6vw,4rem)] leading-[1] font-semibold tracking-[-0.025em] text-paper">
          Changelog
        </h1>
        <p className="text-[17px] leading-relaxed text-ash-300">
          What changed in each release, taken from{' '}
          <a
            href={`${site.repository}/blob/main/CHANGELOG.md`}
            className="rounded-sm text-paper underline underline-offset-4 hover:text-paper focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
          >
            CHANGELOG.md
          </a>
          . Numbers in older entries were right when they were written. For today’s, see the{' '}
          <a
            href="/docs/"
            className="rounded-sm text-paper underline underline-offset-4 hover:text-paper focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
          >
            documentation
          </a>
          .
        </p>
      </header>

      {releases.map((r) => (
        <section key={r.id} id={r.id} aria-labelledby={`${r.id}-title`} className="mt-14 sm:mt-24">
          <div className="mb-12 md:mb-20">
            <h2 id={`${r.id}-title`} className="font-display text-[clamp(1.75rem,3vw,2.25rem)] font-semibold tracking-[-0.025em] text-paper tabular-nums">
              {r.version}
            </h2>
            {r.note && <p className="mt-2 text-[16px] text-ash-300 [overflow-wrap:break-word]">{r.note}</p>}
          </div>
          <Timeline data={timelineEntries(r)} />
        </section>
      ))}
    </div>
  );
}

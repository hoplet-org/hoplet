import Link from 'next/link';
import { ArrowRight } from 'lucide-react';
import { site } from '@/lib/site';
import { CopyCommand } from '@/components/site/copy-command';
import { CornerFrame } from '@/components/site/corner-frame';
import { Section } from './section';

export function Closing() {
  return (
    <Section labelledBy="closing-title" className="py-32 sm:py-44">
      <CornerFrame className="mx-auto max-w-[860px]" size={22} offset={0} bracketClassName="border-mist-400/60">
        <div className="flex flex-col items-start gap-7 px-6 py-12 sm:px-14 sm:py-14">
          <h2
            id="closing-title"
            className="font-display text-[clamp(2.25rem,5vw,3.75rem)] leading-[1.02] font-semibold tracking-[-0.02em] text-balance text-porcelain"
          >
            One command on the server. After that, you work from here.
          </h2>
          <p className="max-w-[54ch] text-[17px] leading-relaxed text-mist-300">
            Needs a Linux server with 1 GB of memory, systemd, and Podman or Docker. The installer checks the download
            before it runs anything.
          </p>
          <CopyCommand command={site.installCommand} className="w-full" />
          <div className="flex flex-wrap items-center gap-x-6 gap-y-3 text-[15px]">
            <Link
              href="/docs/quickstart/"
              className="group inline-flex items-center gap-1.5 font-medium text-porcelain underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft"
            >
              Read the quickstart
              <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden />
            </Link>
            <Link
              href="/download/"
              className="text-mist-400 underline-offset-4 hover:text-porcelain hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft"
            >
              CLI and desktop app
            </Link>
          </div>
        </div>
      </CornerFrame>
    </Section>
  );
}

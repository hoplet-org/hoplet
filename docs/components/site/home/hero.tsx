import Link from 'next/link';
import { ArrowRight } from 'lucide-react';
import { site } from '@/lib/site';
import { CopyCommand } from '@/components/site/copy-command';
import { CornerFrame } from '@/components/site/corner-frame';
import { DashboardMock } from './dashboard-mock';

export function Hero() {
  return (
    <section aria-labelledby="hero-title" className="relative overflow-hidden">
      {/* one soft porcelain light on the basalt desk */}
      <div
        aria-hidden
        className="pointer-events-none absolute inset-x-0 top-0 h-[720px] bg-[radial-gradient(60%_55%_at_70%_20%,rgb(237_241_246/0.07),transparent_70%)]"
      />
      <div className="relative mx-auto w-full max-w-[1200px] px-5 pt-20 pb-24 sm:px-8 sm:pt-28 lg:pt-32">
        <div className="flex max-w-[760px] flex-col items-start gap-7">
          <p className="hero-in flex items-center gap-2.5 font-mono text-[12px] tracking-wide text-mist-400 [animation-delay:0ms]">
            <span className="rounded border border-basalt-600 px-1.5 py-0.5 tabular-nums">v{site.version}</span>
            Self-hosted deploys for your own Linux servers
          </p>
          <h1
            id="hero-title"
            className="hero-in font-display text-[clamp(2.9rem,7.4vw,5.75rem)] leading-[0.96] font-semibold tracking-[-0.03em] text-balance text-porcelain [animation-delay:60ms]"
          >
            Handle your services from&nbsp;here.
          </h1>
          <p className="hero-in max-w-[56ch] text-[18px] leading-[1.6] text-pretty text-mist-300 [animation-delay:120ms]">
            Rig deploys your apps and databases, puts them behind HTTPS, and keeps every server you own in one
            dashboard, on the web or on your desktop. It runs as a single binary, so the server&rsquo;s memory stays
            with your apps.
          </p>
          <div className="hero-in flex w-full max-w-[640px] flex-col gap-3 [animation-delay:180ms]">
            <CopyCommand command={site.installCommand} />
            <p className="text-[13px] text-mist-400">
              Run it once on the server. That&rsquo;s the last time you need the terminal.
            </p>
          </div>
          <div className="hero-in flex flex-wrap items-center gap-x-6 gap-y-3 text-[15px] [animation-delay:220ms]">
            <Link
              href="/docs/quickstart/"
              className="group inline-flex items-center gap-1.5 font-medium text-porcelain underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft"
            >
              Quickstart
              <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden />
            </Link>
            <a
              href={site.repository}
              className="text-mist-400 underline-offset-4 hover:text-porcelain hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft"
            >
              Source on GitHub
            </a>
          </div>
        </div>

        <CornerFrame className="hero-in mt-20 [animation-delay:300ms]" size={18} offset={10} bracketClassName="border-mist-400/50">
          <DashboardMock />
        </CornerFrame>
      </div>
    </section>
  );
}

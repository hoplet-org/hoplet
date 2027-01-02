import { AppWindow, Eye, History, KeyRound, MoonStar, ShieldCheck, Users, Vault } from 'lucide-react';
import catalog from '../../../../packages/ui/src/lib/catalog.json';
import { InfiniteSlider } from '@/components/ui/infinite-slider';
import { cn } from '@/lib/cn';
import { Lede, Section, SectionTitle } from './section';

// Grid adapted from Aceternity UI: https://ui.aceternity.com/components/feature-sections-free

const included = [
  { icon: Eye, title: 'Previews', text: 'Send someone a link to a branch or a local build. It’s deleted 7 days after its last deploy.' },
  { icon: Vault, title: 'Secrets', text: 'API keys are encrypted on the server. hoplet.toml holds only their names, so you can commit it.' },
  { icon: MoonStar, title: 'Idle apps', text: 'Staging can sleep when nobody’s using it. The next visit wakes it up.' },
  { icon: Users, title: 'Team roles', text: 'Let a teammate look without being able to deploy. The audit log shows who changed what.' },
  { icon: ShieldCheck, title: 'Two-factor sign-in', text: 'Protect your account with an authenticator app. You get recovery codes too.' },
  { icon: History, title: 'Server snapshots', text: 'Save your projects, databases and secrets to one file. Restore it on any Hoplet server.' },
  { icon: AppWindow, title: 'Desktop app', text: 'Manage several servers from one window on macOS, Windows or Linux. Build it from source.' },
  { icon: KeyRound, title: 'CLI, API and MCP', text: 'Use Hoplet from scripts, your own tools or an agent. Tokens follow the same roles as people.' },
];

export function Included() {
  return (
    <Section id="free" labelledBy="included-title">
      <SectionTitle id="included-title" className="text-center">Every feature is free</SectionTitle>
      <Lede className="mx-auto mt-5 text-center">There’s no paid plan to upgrade to.</Lede>

      <dl className="mt-[clamp(32px,4vw,56px)] grid sm:grid-cols-2 lg:grid-cols-4">
        {included.map(({ icon: Icon, title, text }, i) => (
          <div
            key={title}
            className={cn(
              'group relative border-ink-700 px-7 py-9 max-sm:border-t max-sm:px-1 max-sm:py-6 sm:border-r sm:max-lg:odd:border-l sm:max-lg:nth-[n+3]:border-t lg:nth-[4n+1]:border-l lg:nth-[n+5]:border-t',
            )}
          >
            <span
              aria-hidden="true"
              className={cn(
                'pointer-events-none absolute inset-0 from-ink-800 to-transparent opacity-0 transition-opacity duration-200 group-hover:opacity-100 max-sm:hidden',
                i < 4 ? 'bg-linear-to-t' : 'bg-linear-to-b',
              )}
            />
            <dt className="relative text-[17px] font-[650]">
              <Icon size={22} strokeWidth={1.6} className="mb-4 text-ash-300" aria-hidden />
              <span
                aria-hidden="true"
                className="absolute bottom-0 -left-7 h-6 w-1 origin-center rounded-r-full bg-ink-600 transition-[height,background-color] duration-200 group-hover:h-8 group-hover:bg-white max-sm:hidden"
              />
              <span className="inline-block transition-transform duration-200 group-hover:translate-x-1.5">{title}</span>
            </dt>
            <dd className="relative mt-2 text-[14.5px] leading-relaxed text-ash-300">{text}</dd>
          </div>
        ))}
      </dl>

      <div className="mt-[clamp(40px,6vw,80px)]">
        <h3 className="text-center text-[17px] text-ash-300">Launch any of {catalog.length} apps from the catalog</h3>
        <InfiniteSlider
          gap={44}
          className="mt-6 [mask-image:linear-gradient(to_right,transparent,#000_12%,#000_88%,transparent)]"
        >
          {catalog.map(({ id, name }) => (
            <span key={id} className="inline-flex items-center gap-3 text-[clamp(1.3rem,2.2vw,1.8rem)] font-[650] tracking-[-0.025em] whitespace-nowrap">
              <img src={`/catalog-logos/${id}.svg`} loading="lazy" alt="" width={34} height={34} className="size-[34px] object-contain" />
              {name}
            </span>
          ))}
        </InfiniteSlider>
      </div>
    </Section>
  );
}

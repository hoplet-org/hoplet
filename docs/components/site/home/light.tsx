import { site } from '@/lib/site';
import { Section, SectionTitle } from './section';
import { ServerStack } from './server-stack';

export function Light() {
  return (
    <Section id="memory" labelledBy="light-title" className="grid items-center gap-8 md:grid-cols-[3fr_2fr]">
      <div className="max-w-[62ch] space-y-6 text-mist-300 leading-relaxed">
        <SectionTitle id="light-title">Leaves room for your apps</SectionTitle>
        <p>Start with an x86_64 Linux server running systemd. We recommend at least <strong className="text-porcelain whitespace-nowrap">1&nbsp;GB of RAM</strong> and <strong className="text-porcelain whitespace-nowrap">10&nbsp;GB of free disk space</strong>. Allow extra capacity for your apps and builds.</p>
        <p>In our <a className="text-porcelain underline underline-offset-4" href={`${site.repository}/blob/main/docs/performance-optimization-2026-11-24.md`}>Linux benchmark</a>, <code>rig-server</code> used <strong className="text-porcelain tabular-nums whitespace-nowrap">16.9&nbsp;MiB</strong> of resident memory at idle after startup. That excludes Caddy, the container engine and your workloads.</p>
        <p>One Rust binary serves the dashboard and API. SQLite stores project settings and deployment history. Caddy routes traffic and manages HTTPS.</p>
      </div>
      <ServerStack />
    </Section>
  );
}

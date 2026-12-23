import Link from 'next/link';
import SpotlightCard from '@/components/ui/spotlight-card';
import { site } from '@/lib/site';
import { Section, SectionTitle } from './section';

export function Closing() {
  return (
    <Section labelledBy="closing-title">
      <SpotlightCard ambient intensity={0.13} spotlightSize={420} className="flex flex-col items-center px-6 py-[clamp(56px,8vw,112px)] text-center">
        <SectionTitle id="closing-title" className="max-w-[15ch] text-[clamp(2.2rem,5vw,4rem)] leading-[1.05]">
          Set up Hoplet on your server
        </SectionTitle>
        <p className="mt-5 max-w-[50ch] text-[17px] leading-relaxed text-ash-300">
          Build it on your laptop, copy it to a Linux server and run the installer over SSH.
          Then create your account within 30 minutes, before the setup token expires.
        </p>
        <div className="launch-actions mt-7">
          <Link href="/download/">Get Hoplet</Link>
          <Link href={site.sourceInstallHref}>Read the install guide</Link>
        </div>
      </SpotlightCard>
    </Section>
  );
}

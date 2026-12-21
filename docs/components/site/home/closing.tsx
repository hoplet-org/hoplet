import Link from 'next/link';
import { ArrowRight } from 'lucide-react';
import { site } from '@/lib/site';
import { Section, SectionTitle } from './section';

export function Closing() {
  return (
    <Section labelledBy="closing-title">
      <SectionTitle id="closing-title">Build Rig from source</SectionTitle>
      <p className="mt-5 max-w-[58ch] text-[17px] leading-relaxed text-mist-300">
        Package Rig on your laptop, transfer it to your Linux server and install it over SSH.
        Once the installer prints your setup token, you have 30 minutes to claim the server.
      </p>
      <div className="launch-actions mt-7">
        <Link href={site.sourceInstallHref}>Build from source <ArrowRight size={17} /></Link>
        <Link href={site.claimServerHref}>Claim your server</Link>
      </div>
    </Section>
  );
}

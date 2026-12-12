import Link from 'next/link';
import { ArrowUpRight, KeyRound, ShieldCheck, Smartphone } from 'lucide-react';
import { Lede, Section, SectionTitle } from './section';

const notes = [
  { icon: Smartphone, text: 'Pair a server with a short code from its dashboard. You can revoke access for one laptop at a time.' },
  { icon: KeyRound, text: 'Rig Desktop stores device tokens in your operating system’s keychain.' },
  { icon: ShieldCheck, text: 'If a pinned certificate changes, Rig asks you to verify it before reconnecting.' },
];

export function Servers() {
  return (
    <Section id="desktop" labelledBy="servers-title" className="pb-0">
      <div className="grid items-center gap-10 lg:grid-cols-2 lg:gap-20">
        <div className="flex flex-col gap-5">
          <SectionTitle id="servers-title">One desktop app for all your servers</SectionTitle>
          <Lede>
            Check a build on your home server, then switch to production to tail the logs or open a shell. Rig Desktop keeps every paired server in the sidebar on macOS, Windows and Linux.
          </Lede>
          <Link href="/download/#desktop" className="inline-flex w-fit items-center gap-2 text-porcelain hover:underline">
            Build Rig Desktop <ArrowUpRight size={17} />
          </Link>
        </div>
        <ul className="divide-y divide-basalt-700">
          {notes.map(({ icon: Icon, text }) => (
            <li key={text} className="flex items-center gap-4 py-5 text-[15px] text-mist-300">
              <Icon className="size-5 shrink-0 text-porcelain" aria-hidden />
              {text}
            </li>
          ))}
        </ul>
      </div>
    </Section>
  );
}

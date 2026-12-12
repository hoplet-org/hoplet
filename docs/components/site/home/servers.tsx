import { KeyRound, ShieldCheck, Smartphone } from 'lucide-react';
import { Lede, Section, SectionTitle } from './section';
import { CornerFrame } from '@/components/site/corner-frame';

const servers = [
  { name: 'hetzner-1', host: '4 GB VPS', access: 'public', services: 6, mem: 41, memText: '1.6 / 4 GB', state: 'All live' },
  { name: 'homelab', host: 'Mini PC in the closet', access: 'tailscale', services: 9, mem: 58, memText: '9.2 / 16 GB', state: 'All live' },
  { name: 'staging', host: '2 GB VPS', access: 'lan', services: 4, mem: 47, memText: '0.9 / 2 GB', state: '1 preview' },
  { name: 'client-acme', host: '1 GB VPS', access: 'public', services: 2, mem: 38, memText: '0.4 / 1 GB', state: 'All live' },
];

const notes = [
  { icon: Smartphone, text: 'Add a server with its address and a pairing code from its dashboard.' },
  { icon: KeyRound, text: 'Tokens stay in your OS keychain. The window never sees them.' },
  { icon: ShieldCheck, text: 'Each server’s TLS certificate is pinned, including self-signed LAN ones.' },
];

export function Servers() {
  return (
    <Section labelledBy="servers-title" className="py-28 sm:py-36">
      <div className="grid gap-10 lg:grid-cols-[minmax(0,5fr)_minmax(0,7fr)] lg:gap-16">
        <div className="flex flex-col gap-6">
          <SectionTitle id="servers-title">Every server you run, in one window.</SectionTitle>
          <Lede>
            Rig Desktop keeps your VPS, your homelab and your client’s box side by side. Switch servers the way you
            switch tabs. No second dashboard, no SSH session to check what’s running.
          </Lede>
          <ul className="mt-2 flex flex-col gap-3.5">
            {notes.map(({ icon: Icon, text }) => (
              <li key={text} className="flex gap-3 text-[15px] leading-relaxed text-mist-300">
                <Icon className="mt-1 size-4 shrink-0 text-indigo-soft" aria-hidden />
                {text}
              </li>
            ))}
          </ul>
        </div>

        <CornerFrame className="self-start">
          <div className="overflow-x-auto rounded-xl border border-basalt-700 bg-basalt-850">
            <table className="w-full min-w-[560px] text-left text-[14px]">
              <caption className="sr-only">Example servers in Rig Desktop (illustrative data)</caption>
              <thead>
                <tr className="border-b border-basalt-700 text-[12px] text-mist-400">
                  <th scope="col" className="px-5 py-3 font-medium">Server</th>
                  <th scope="col" className="px-3 py-3 font-medium">Access</th>
                  <th scope="col" className="px-3 py-3 text-right font-medium">Services</th>
                  <th scope="col" className="px-5 py-3 font-medium">Memory</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-basalt-700">
                {servers.map((s) => (
                  <tr key={s.name}>
                    <th scope="row" className="px-5 py-4 font-normal">
                      <span className="block font-medium text-porcelain">{s.name}</span>
                      <span className="block text-[12.5px] text-mist-400">{s.host}</span>
                    </th>
                    <td className="px-3 py-4 font-mono text-[12.5px] text-mist-300">{s.access}</td>
                    <td className="px-3 py-4 text-right font-mono text-[12.5px] text-mist-300 tabular-nums">{s.services}</td>
                    <td className="px-5 py-4">
                      <div className="flex items-center gap-3">
                        <div className="h-1.5 w-20 overflow-hidden rounded-full bg-basalt-700" aria-hidden>
                          <div className="h-full rounded-full bg-indigo" style={{ width: `${s.mem}%` }} />
                        </div>
                        <span className="font-mono text-[12px] whitespace-nowrap text-mist-300 tabular-nums">{s.memText}</span>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="border-t border-basalt-700 px-5 py-2.5 text-[11.5px] text-mist-400">Illustrative data</p>
          </div>
        </CornerFrame>
      </div>
    </Section>
  );
}

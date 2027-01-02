'use client';

import { useState } from 'react';
import { Database, Globe, Power, Server } from 'lucide-react';
import { TerminalFrame } from '@/components/ui/terminal';

export function ServiceExample() {
  const [offline, setOffline] = useState(false);
  return (
    <TerminalFrame title="Example server" className="mt-auto">
      <div className="divide-y divide-ink-700 px-4 text-sm">
        <div className="flex flex-wrap items-center justify-between gap-2 py-3">
          <code className={offline ? 'text-ash-400 line-through' : ''}>hoplet-server</code>
          <button
            type="button"
            className="flex items-center gap-2 rounded-lg border border-ink-600 px-3 py-2 hover:bg-ink-800"
            onClick={() => setOffline(!offline)}
          >
            <Power size={14} aria-hidden /> {offline ? 'Start' : 'Stop'} Hoplet
          </button>
        </div>
        {[
          { icon: Globe, name: 'Caddy', status: 'HTTPS active' },
          { icon: Server, name: 'Web app', status: '200 OK' },
          { icon: Database, name: 'Postgres', status: 'Running' },
        ].map(({ icon: Icon, name, status }) => (
          <div key={name} className="flex items-center gap-2 py-3">
            <Icon size={15} className="text-ash-400" aria-hidden /> {name}
            <span className="ml-auto text-term-ok">{status}</span>
          </div>
        ))}
      </div>
      <p aria-live="polite" className="border-t border-ink-700 bg-ink-900 px-4 py-3 text-sm text-ash-300">
        {offline ? 'Hoplet is offline. Your app is still serving traffic.' : 'Stop Hoplet here to see what stays online.'}
      </p>
    </TerminalFrame>
  );
}

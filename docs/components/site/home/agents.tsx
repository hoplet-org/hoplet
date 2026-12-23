'use client';

import { useRef, useState } from 'react';
import Link from 'next/link';
import { Check, X } from 'lucide-react';
import { CopyCommand } from '../copy-command';
import { Section, SectionTitle } from './section';

type Decision = 'waiting' | 'approved' | 'rejected';

const limits = [
  'A Viewer token can read logs and metrics but can’t change anything.',
  'Agents can set a secret. They can’t read one back.',
  'An agent’s token can’t approve its own plan.',
];

export function Agents() {
  const [decision, setDecision] = useState<Decision>('waiting');
  const result = useRef<HTMLParagraphElement>(null);
  const approve = useRef<HTMLButtonElement>(null);

  function decide(next: Decision) {
    setDecision(next);
    requestAnimationFrame(() => (next === 'waiting' ? approve : result).current?.focus({ preventScroll: true }));
  }

  return (
    <Section id="agents" labelledBy="agents-title">
      <SectionTitle id="agents-title" className="text-[clamp(2.5rem,6.4vw,5rem)]!">
        <span className="sm:block">Your agent finds the fix.</span> <span className="sm:block">You approve it.</span>
      </SectionTitle>

      <div className="agent-layout">
        <div className="agent-copy">
          <p>
            Rig comes with an MCP server, so Claude Code, Cursor and other agents can deploy, read logs and
            plan changes on your server. By default, an agent’s <code>rig.toml</code> changes wait for a person.
          </p>
          <CopyCommand context="Connect Claude Code" label="Copy MCP command" command={'claude mcp add rig \\\n  -e RIG_URL=https://rig.example.com \\\n  -e RIG_TOKEN=rig_your_token \\\n  -- rig mcp'} />
          <ul>
            {limits.map((limit) => (
              <li key={limit}>{limit}</li>
            ))}
          </ul>
          <div className="agent-links">
            <Link href="/docs/mcp/">Set up your agent</Link>
            <Link href="/docs/mcp/security-and-guardrails/">Keep agents safe</Link>
          </div>
        </div>

        <figure className="agent-session" aria-label="Example agent session">
          <figcaption>Example session. Try the buttons.</figcaption>
          <p className="from-you">Why does acme/web keep restarting?</p>
          <ol>
            <li>
              <code>get_app</code>
              <span>Last crash: ran out of memory (limit 512 MB)</span>
            </li>
            <li>
              <code>get_metrics</code>
              <span>Memory climbs to 512 MB, then drops</span>
            </li>
          </ol>
          <p>It’s hitting its memory limit. I’ve planned a higher one.</p>

          <div className="agent-plan" data-decision={decision}>
            <h3 className="font-display">Change to acme</h3>
            <pre>
              <code>
                <span>services.web.memory.max</span>
                {'\n'}
                <del>512M</del> → <ins>1G</ins>
              </code>
            </pre>
            {decision === 'waiting' ? (
              <div className="agent-actions" role="group" aria-label="Example approval">
                <button ref={approve} type="button" onClick={() => decide('approved')}>
                  Approve change
                </button>
                <button type="button" onClick={() => decide('rejected')}>
                  Reject
                </button>
              </div>
            ) : (
              <p ref={result} tabIndex={-1} className="agent-result">
                {decision === 'approved' ? <Check size={17} aria-hidden /> : <X size={17} aria-hidden />}
                {decision === 'approved' ? 'Approved. The agent can now apply it.' : 'Rejected. Nothing changed on your server.'}
                <button type="button" onClick={() => decide('waiting')}>
                  Start over
                </button>
              </p>
            )}
          </div>
        </figure>
      </div>
    </Section>
  );
}

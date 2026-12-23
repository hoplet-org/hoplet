import Link from 'next/link';
import { CopyCommand } from '../copy-command';
import { AgentSession } from './agent-session';
import { Section, SectionTitle } from './section';

const limits = [
  'Give it a Viewer token and it can look but not change anything.',
  'It can set a secret, but never read one back.',
  'It can’t approve its own changes.',
];

export function Agents() {
  return (
    <Section id="agents" labelledBy="agents-title">
      <SectionTitle id="agents-title">
        <span className="sm:block">Your agent finds the fix.</span> <span className="sm:block">You approve it.</span>
      </SectionTitle>

      <div className="agent-layout">
        <div className="agent-copy">
          <p>
            Connect Claude Code, Cursor or another MCP client. It can deploy, read logs and work out what went
            wrong. When it wants to change <code>hoplet.toml</code>, it waits for your approval by default.
          </p>
          <CopyCommand context="Connect Claude Code" label="Copy MCP command" command={'claude mcp add hoplet \\\n  -e HOPLET_URL=https://hoplet.example.com \\\n  -e HOPLET_TOKEN=hoplet_your_token \\\n  -- hoplet mcp'} />
          <ul>
            {limits.map((limit) => (
              <li key={limit}>{limit}</li>
            ))}
          </ul>
          <div className="agent-links">
            <Link href="/docs/mcp/">Set up your agent</Link>
            <Link href="/docs/mcp/security-and-guardrails/">See what agents can do</Link>
          </div>
        </div>

        <AgentSession />
      </div>
    </Section>
  );
}

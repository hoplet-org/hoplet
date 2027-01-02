import Link from 'next/link';
import { CopyCommand } from '../copy-command';
import { AgentSession } from './agent-session';
import { Section, SectionTitle } from './section';

const limits = [
  'Give it a Viewer token and it can look but not change anything.',
  'It can set a secret, but never read one back.',
  'By default, you approve changes to hoplet.toml before the agent applies them.',
];

export function Agents() {
  return (
    <Section id="agents" labelledBy="agents-title">
      <SectionTitle id="agents-title">
        Manage your server from chat
      </SectionTitle>

      <div className="agent-layout">
        <div className="agent-copy">
          <p>
            Connect Claude Code, Cursor or another agent to Hoplet’s built-in MCP server. Ask it to deploy a branch, back up a database or investigate a crash without opening the dashboard.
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

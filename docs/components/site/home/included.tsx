import { Section, SectionTitle } from './section';

const included = [
  'Unlimited apps and databases',
  'Team roles and the audit log',
  'Two-factor sign-in',
  'Scheduled, encrypted backups',
  'Preview deployments',
  'Crash alerts',
  'The CLI, API and MCP server',
  'Whole-server snapshots',
];

export function Included() {
  return (
    <div className="included">
      <Section id="free" labelledBy="included-title">
        <SectionTitle id="included-title" className="text-inherit!">
          Free means all of it
        </SectionTitle>
        <p className="included-lede">There’s no paid plan, so nothing is waiting behind one.</p>
        <ul>
          {included.map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
      </Section>
    </div>
  );
}

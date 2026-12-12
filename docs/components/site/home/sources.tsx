import { Lede, Section, SectionTitle } from './section';

const sources = [
  { what: 'A Git repository', how: 'Connect the GitHub App or paste any Git URL. Rig detects the framework and builds it, or uses your Dockerfile.', code: 'build_type = "auto"' },
  { what: 'A folder on your laptop', how: 'Ship your working copy without a commit. The image builds on your machine, and only changed layers go up.', code: 'rig up' },
  { what: 'A compiled binary', how: 'Hand Rig a Linux binary and it runs behind a domain with a health check.', code: 'rig up ./target/release/api' },
  { what: 'A container image', how: 'Any image from any registry, with env, volumes and limits.', code: 'image = "ghcr.io/you/app:1.4"' },
  { what: 'A Compose file', how: 'Multi-service stacks keep their shape. Each service can get its own domain.', code: 'build_type = "compose"' },
  { what: 'A static site', how: 'Built once, pre-compressed, and served by Caddy directly.', code: 'build_type = "spa"' },
  { what: 'Containers already running', how: 'Bring them over from Coolify, Dokploy or plain Docker, with a dry run first.', code: 'rig adopt --dry-run' },
];

export function Sources() {
  return (
    <Section labelledBy="sources-title" className="pb-28 sm:pb-36">
      <div className="flex flex-col gap-6">
        <SectionTitle id="sources-title" className="max-w-[18ch]">Deploy what you already have.</SectionTitle>
        <Lede>Five build types and a few shortcuts. Databases are a click: PostgreSQL, MySQL, MariaDB, Redis and MongoDB, with scheduled backups.</Lede>
      </div>
      <ul className="mt-14 border-t border-basalt-700">
        {sources.map((s) => (
          <li
            key={s.what}
            className="group grid gap-2 border-b border-basalt-700 py-5 transition-colors duration-150 hover:bg-basalt-850/60 md:grid-cols-[minmax(0,4fr)_minmax(0,6fr)_minmax(0,4fr)] md:items-baseline md:gap-8 md:px-3"
          >
            <span className="font-display text-[21px] font-medium text-porcelain">{s.what}</span>
            <span className="text-[15px] leading-relaxed text-mist-300">{s.how}</span>
            <code className="font-mono text-[13px] text-mulberry-soft md:text-right">{s.code}</code>
          </li>
        ))}
      </ul>
    </Section>
  );
}

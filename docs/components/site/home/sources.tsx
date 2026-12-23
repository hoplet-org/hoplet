import Link from 'next/link';
import { Section, SectionTitle } from './section';

const sources = [
  {
    have: 'A Git repository',
    code: 'git push',
    result: 'Turn on deploy on push, and Hoplet builds each new commit. It works behind a firewall too.',
    href: '/docs/platform/git-and-webhooks/',
  },
  {
    have: 'A folder on your laptop',
    code: 'hoplet up',
    result: 'Deploy before you commit. Later runs upload only what changed.',
    href: '/docs/platform/local-deploys/',
  },
  {
    have: 'A compiled binary',
    code: 'hoplet up ./target/release/api',
    result: 'Hoplet checks that it matches your server’s processor and wraps it in a container.',
    href: '/docs/platform/local-deploys/#deploy-a-compiled-binary',
  },
  {
    have: 'A container image',
    code: 'image = "ghcr.io/you/app:1.4"',
    result: 'Set the port, variables and memory limit. Hoplet pulls the image and runs it.',
    href: '/docs/platform/apps-and-deployments/',
  },
  {
    have: 'A Compose file',
    code: 'build_type = "compose"',
    result: 'Deploy every service together and give the web one a domain.',
    href: '/docs/platform/apps-and-deployments/#choose-how-its-built',
  },
  {
    have: 'A static site',
    code: 'build_type = "spa"',
    result: 'Caddy serves the built files, so there’s no app container to keep running.',
    href: '/docs/platform/apps-and-deployments/#choose-how-its-built',
  },
  {
    have: 'Containers already running',
    code: 'hoplet adopt --dry-run',
    result: 'Preview the move from Docker, Podman, Coolify or Dokploy. Volumes stay where they are.',
    href: '/docs/platform/adopt-containers/',
  },
];

export function Sources() {
  return (
    <Section id="sources" labelledBy="sources-title">
      <SectionTitle id="sources-title" className="max-w-[18ch]">
        Start with what you have
      </SectionTitle>
      <ul className="source-list">
        {sources.map(({ have, code, result, href }) => (
          <li key={have}>
            <h3 className="font-display">
              <Link href={href}>{have}</Link>
            </h3>
            <code>{code}</code>
            <p>{result}</p>
          </li>
        ))}
      </ul>
    </Section>
  );
}

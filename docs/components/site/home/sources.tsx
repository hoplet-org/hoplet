'use client';

import Link from 'next/link';
import {
  ArrowDownToLine,
  ArrowRight,
  Box,
  ChevronDown,
  FileCode,
  Folder,
  GitBranch,
  Layers,
  Terminal,
} from 'lucide-react';
import { useId, useRef, useState, type KeyboardEvent } from 'react';
import styles from './features.module.css';
import { Lede, Section, SectionTitle } from './section';

type SourceItem = {
  id: string;
  label: string;
  title: string;
  detail: string;
  format: string;
  code: string;
  icon: typeof GitBranch;
  docHref?: string;
  docLabel?: string;
};

const sources: SourceItem[] = [
  {
    id: 'git',
    label: 'Git repository',
    title: 'Push to a branch',
    detail:
      'Connect GitHub or paste a Git URL. If your server sits behind a firewall, Rig can poll the branch for new commits.',
    format: 'rig.toml',
    code: 'build_type = "auto"',
    icon: GitBranch,
    docHref: '/docs/platform/git-and-webhooks/',
    docLabel: 'Git & webhooks guide',
  },
  {
    id: 'local',
    label: 'Local folder',
    title: 'Deploy before you commit',
    detail:
      'Run rig up in your project folder. With a local build, your laptop does the work and sends only the image layers the server needs.',
    format: 'Terminal',
    code: 'rig up',
    icon: Folder,
    docHref: '/docs/cli/deployments-and-logs/#local-folder-and-binary-deploys-rig-up',
    docLabel: 'Local folder deploys',
  },
  {
    id: 'binary',
    label: 'Linux binary',
    title: 'Run a compiled binary',
    detail:
      'Already built your Go or Rust app? Rig checks that the Linux binary matches your server’s architecture and packages it in a container.',
    format: 'Terminal',
    code: 'rig up ./target/release/api',
    icon: Terminal,
    docHref: '/docs/cli/deployments-and-logs/#local-folder-and-binary-deploys-rig-up',
    docLabel: 'Direct binary deploys',
  },
  {
    id: 'image',
    label: 'Container image',
    title: 'Pull a prebuilt image',
    detail:
      'Point Rig at an image in your registry, then set the port, environment variables, and memory limit.',
    format: 'rig.toml',
    code: 'image = "ghcr.io/you/app:1.4"',
    icon: Box,
    docHref: '/docs/platform/apps-and-deployments/#application-sources',
    docLabel: 'Image sources guide',
  },
  {
    id: 'compose',
    label: 'Compose file',
    title: 'Keep your docker-compose.yml',
    detail:
      'Give the web service a public domain and keep the worker on the project’s private network.',
    format: 'rig.toml',
    code: 'build_type = "compose"',
    icon: Layers,
    docHref: '/docs/platform/apps-and-deployments/#build-strategies-auto-dockerfile-railpack-spa-compose',
    docLabel: 'Compose build guide',
  },
  {
    id: 'static',
    label: 'Static site',
    title: 'Serve a static site with Caddy',
    detail:
      'Caddy serves the built files directly, so there’s no app container to keep running. A rollback points Caddy back to the previous build.',
    format: 'rig.toml',
    code: 'build_type = "spa"',
    icon: FileCode,
    docHref: '/docs/platform/apps-and-deployments/#build-strategies-auto-dockerfile-railpack-spa-compose',
    docLabel: 'Static & SPA guide',
  },
  {
    id: 'adopt',
    label: 'Running containers',
    title: 'Adopt existing containers safely',
    detail:
      'Import unmanaged Docker, Podman, Compose, Coolify, or Dokploy workloads. A dry run previews the proposed rig.toml before anything changes, and existing volumes stay in place.',
    format: 'Terminal',
    code: 'rig adopt --dry-run',
    icon: ArrowDownToLine,
    docHref: '/docs/cli/deployments-and-logs/#adopt-existing-containers-rig-adopt',
    docLabel: 'Container adoption guide',
  },
];

export function Sources() {
  const [selected, setSelected] = useState(0);
  const tabs = useRef<(HTMLButtonElement | null)[]>([]);
  const selectId = useId();

  function handleTabKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const last = sources.length - 1;
    let next: number;

    switch (event.key) {
      case 'ArrowLeft':
        next = index === 0 ? last : index - 1;
        break;
      case 'ArrowRight':
        next = index === last ? 0 : index + 1;
        break;
      case 'Home':
        next = 0;
        break;
      case 'End':
        next = last;
        break;
      default:
        return;
    }

    event.preventDefault();
    setSelected(next);
    tabs.current[next]?.focus();
  }

  return (
    <div className={styles.sectionBand}>
      <Section labelledBy="sources-title" className="pb-0">
        <div className="flex flex-col gap-4">
          <SectionTitle id="sources-title" className="max-w-[18ch]">
            Deploy from any source
          </SectionTitle>
          <Lede>
            You can use a different source for each service. Your API might live in Git while your worker comes from a private registry or an existing container.
          </Lede>
        </div>

        <div className={styles.sourceSelector}>
          <div className={styles.sourceSelectWrap}>
            <label htmlFor={selectId} className={styles.sourceSelectLabel}>
              Deployment source ({selected + 1} of {sources.length})
            </label>
            <div className={styles.sourceSelectBox}>
              <select
                id={selectId}
                className={styles.sourceSelect}
                value={sources[selected].id}
                onChange={(event) => {
                  const idx = sources.findIndex((item) => item.id === event.target.value);
                  if (idx >= 0) setSelected(idx);
                }}
              >
                {sources.map(({ id, label }) => (
                  <option key={id} value={id}>
                    {label}
                  </option>
                ))}
              </select>
              <ChevronDown size={16} aria-hidden="true" className={styles.sourceSelectChevron} />
            </div>
          </div>

          <div className={styles.sourceTabs} role="tablist" aria-label="Deployment source">
            {sources.map(({ id, label, icon: Icon }, index) => (
              <button
                key={id}
                ref={(button) => {
                  tabs.current[index] = button;
                }}
                id={`source-tab-${id}`}
                type="button"
                role="tab"
                aria-selected={selected === index}
                aria-controls={`source-panel-${id}`}
                tabIndex={selected === index ? 0 : -1}
                onClick={() => setSelected(index)}
                onKeyDown={(event) => handleTabKey(event, index)}
              >
                <Icon size={15} strokeWidth={1.7} aria-hidden="true" />
                <span>{label}</span>
              </button>
            ))}
          </div>

          {sources.map(({ id, title, detail, format, code, docHref, docLabel }, index) => (
            <div
              key={id}
              id={`source-panel-${id}`}
              className={styles.sourcePanel}
              role="tabpanel"
              aria-labelledby={`source-tab-${id}`}
              tabIndex={0}
              hidden={selected !== index}
            >
              <div className={styles.sourceDetail}>
                <h3>{title}</h3>
                <p>{detail}</p>
                {docHref && docLabel && (
                  <Link href={docHref} className={styles.inlineLink}>
                    <span>{docLabel}</span>
                    <ArrowRight size={13} aria-hidden="true" />
                  </Link>
                )}
              </div>
              <div className={styles.sourceExample}>
                <span>{format}</span>
                <pre>
                  <code>{code}</code>
                </pre>
              </div>
            </div>
          ))}
        </div>
      </Section>
    </div>
  );
}

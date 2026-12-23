'use client';

import { useEffect, useRef, useState, type RefObject } from 'react';
import Link from 'next/link';
import { useInView, useReducedMotion } from 'motion/react';
import { ArrowRight, Boxes, Container, Database, FileCode, Folder, GitBranch, Globe, Layers, PanelsTopLeft, Share2 } from 'lucide-react';
import { HopletIcon } from '@/components/hoplet-mark';
import { AnimatedBeam } from '@/components/ui/animated-beam';
import { FlipWords } from '@/components/ui/flip-words';
import { Section, SectionTitle } from './section';

const sources = [
  {
    word: 'Git repo',
    have: 'Git repository',
    icon: GitBranch,
    code: 'git push',
    result: 'Turn on deploy on push and Hoplet builds every new commit, even if your server is behind a firewall.',
    href: '/docs/platform/git-and-webhooks/',
  },
  {
    word: 'local folder',
    have: 'Local folder',
    icon: Folder,
    code: 'hoplet up',
    result: 'Deploy before you commit. After the first run, only your changes are uploaded.',
    href: '/docs/platform/local-deploys/',
  },
  {
    word: 'binary',
    have: 'Compiled binary',
    icon: FileCode,
    code: 'hoplet up ./target/release/api',
    result: 'Skip the Dockerfile. Hoplet checks that the binary fits your server’s processor, then puts it in a container.',
    href: '/docs/platform/local-deploys/#deploy-a-compiled-binary',
  },
  {
    word: 'image',
    have: 'Container image',
    icon: Container,
    code: 'image = "ghcr.io/you/app:1.4"',
    result: 'Already built it? Hoplet pulls the image and runs it with your port, variables and memory limit.',
    href: '/docs/platform/apps-and-deployments/',
  },
  {
    word: 'Compose file',
    have: 'Compose file',
    icon: Layers,
    code: 'build_type = "compose"',
    result: 'All your services deploy together. Pick the one that gets the domain.',
    href: '/docs/platform/apps-and-deployments/#choose-how-its-built',
  },
  {
    word: 'static site',
    have: 'Static site',
    icon: PanelsTopLeft,
    code: 'build_type = "spa"',
    result: 'Hoplet builds the files and Caddy serves them. No app container sits in memory.',
    href: '/docs/platform/apps-and-deployments/#choose-how-its-built',
  },
  {
    word: 'containers',
    have: 'Running containers',
    icon: Boxes,
    code: 'hoplet adopt --dry-run',
    result: 'See what would move from Docker, Podman, Coolify or Dokploy before you commit to it. Volumes stay where they are.',
    href: '/docs/platform/adopt-containers/',
  },
];

const results = [
  { label: 'App with HTTPS', icon: Globe },
  { label: 'Database', icon: Database },
  { label: 'Preview link', icon: Share2 },
];

function useNodeRefs(count: number) {
  const refs = useRef<RefObject<HTMLSpanElement | null>[]>([]);
  if (refs.current.length === 0) refs.current = Array.from({ length: count }, () => ({ current: null }));
  return refs.current;
}

export function Sources() {
  const [active, setActive] = useState(0);
  const [paused, setPaused] = useState(false);
  const map = useRef<HTMLDivElement>(null);
  const hub = useRef<HTMLDivElement>(null);
  const from = useNodeRefs(sources.length);
  const to = useNodeRefs(results.length);
  const visible = useInView(map, { margin: '100px' });
  const still = useReducedMotion();
  const current = sources[active];

  useEffect(() => {
    if (paused || still || !visible) return;
    const timer = setInterval(() => setActive((i) => (i + 1) % sources.length), 3000);
    return () => clearInterval(timer);
  }, [paused, still, visible]);

  return (
    <Section id="sources" labelledBy="sources-title">
      <SectionTitle id="sources-title" className="text-center text-[clamp(2.2rem,5.6vw,4.25rem)] leading-[1.1]">
        <span className="sr-only">Deploy what you already have</span>
        <span aria-hidden="true">
          Deploy your <br className="sm:hidden" />
          <FlipWords word={current.word} className="text-ash-400" />
        </span>
      </SectionTitle>

      <div
        ref={map}
        className="source-map"
        onMouseEnter={() => setPaused(true)}
        onMouseLeave={() => setPaused(false)}
        onFocus={() => setPaused(true)}
        onBlur={() => setPaused(false)}
      >
        {visible && (
          <>
            {sources.map(({ have }, i) => (
              <AnimatedBeam
                key={have}
                containerRef={map}
                fromRef={from[i]}
                toRef={hub}
                curvature={(3 - i) * 22}
                delay={i * 0.45}
                duration={4}
                pathColor="#fff"
                pathOpacity={i === active ? 0.55 : 0.13}
              />
            ))}
            {results.map(({ label }, i) => (
              <AnimatedBeam
                key={label}
                containerRef={map}
                fromRef={hub}
                toRef={to[i]}
                curvature={(1 - i) * 40}
                delay={1.2 + i * 0.5}
                duration={4}
                pathColor="#fff"
                pathOpacity={0.13}
              />
            ))}
          </>
        )}
        <ul className="source-list">
          {sources.map(({ have, icon: Icon, href }, i) => (
            <li key={have}>
              <Link
                href={href}
                data-active={i === active || undefined}
                onMouseEnter={() => setActive(i)}
                onFocus={() => setActive(i)}
              >
                <Icon size={17} aria-hidden />
                {have}
                <span ref={from[i]} aria-hidden="true" className="absolute top-1/2 right-0" />
              </Link>
            </li>
          ))}
        </ul>
        <div ref={hub} className="source-hub">
          <HopletIcon className="w-[58%]" />
        </div>
        <ul className="source-results" aria-label="What you get">
          {results.map(({ label, icon: Icon }, i) => (
            <li key={label}>
              <span ref={to[i]} aria-hidden="true" className="absolute top-1/2 left-0" />
              <Icon size={17} aria-hidden />
              {label}
            </li>
          ))}
        </ul>
      </div>

      <div className="source-detail">
        <TypedCode key={current.code} text={current.code} />
        <p>{current.result}</p>
        <Link href={current.href}>
          How it works <ArrowRight size={14} aria-hidden />
        </Link>
      </div>
    </Section>
  );
}

/** The command or setting for the current source, typed out like someone entering it. */
function TypedCode({ text }: { text: string }) {
  const shell = !text.includes(' = ');
  return (
    <code className="source-code">
      {shell && <b aria-hidden="true">$ </b>}
      {[...text].map((letter, i) => (
        <span key={i} style={{ animationDelay: `${150 + i * 28}ms` }}>{letter}</span>
      ))}
      <i className="terminal-cursor" />
    </code>
  );
}

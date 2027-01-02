'use client';

import Link from 'next/link';
import { useState } from 'react';
import { Archive, Box, Cpu, GitBranch, Server, FileSearch, HardDriveDownload } from 'lucide-react';
import SpotlightCard from '@/components/ui/spotlight-card';
import { motion, useReducedMotion } from 'motion/react';
import { DeploymentRoute } from '@/components/ui/deployment-route';
import { Terminal } from '@/components/ui/terminal';
import { Section, SectionTitle, Lede } from './section';

const guide = 'inline-flex min-h-11 items-center underline underline-offset-[6px] decoration-ink-600 hover:decoration-white';
const split = 'grid items-center gap-8 lg:grid-cols-[2fr_3fr] lg:gap-20';

function Choices({ label, items, selected, choose }: {
  label: string; items: string[]; selected: number; choose: (i: number) => void;
}) {
  return (
    <div role="group" aria-label={label} className="flex flex-wrap gap-1">
      {items.map((item, i) => (
        <button key={item} type="button" aria-pressed={selected === i} onClick={() => choose(i)}
          className="min-h-11 rounded-full px-4 text-sm font-medium text-ash-300 hover:bg-ink-800 aria-pressed:bg-paper aria-pressed:text-ink-950">
          {item}
        </button>
      ))}
    </div>
  );
}

const migration = [
  {
    label: 'Scan', cmd: 'hoplet migrate scan --engine docker',
    detail: 'See which containers need review and which belong to your existing platform.',
    lines: ['review    coolify    running    billing-api (1 writable mounts)', 'blocked   unknown    running    traefik (0 writable mounts)'],
  },
  {
    label: 'Plan', cmd: 'hoplet migrate plan --source coolify --url https://coolify.example.com --json',
    detail: 'Review the plan for your Coolify apps before you export a draft. Your current proxy still serves traffic.',
  },
  {
    label: 'Import data', cmd: 'hoplet db import shop-copy shop.dump --project production',
    detail: 'Import a PostgreSQL dump into a new database. Test the copy before you change where your domain points.',
  },
];

// Stacked panels after Aceternity UI Tabs — https://ui.aceternity.com/components/tabs
export function Migration() {
  const still = useReducedMotion();
  const [index, select] = useState(0);
  const step = migration[index];
  return (
    <Section id="migration" labelledBy="migration-title" className={split}>
      <div className="grid gap-4">
        <SectionTitle id="migration-title">Already hosting something?</SectionTitle>
        <Lede>Scan Docker, Podman, Coolify or Dokploy before installing Hoplet. On a Docker host, you can set up Hoplet privately while your current apps stay online.</Lede>
        <Link className={guide} href="/docs/platform/migration/">Plan your migration</Link>
      </div>
      <div className="grid min-w-0 gap-5">
        <Choices label="Migration examples" items={migration.map(s => s.label)} selected={index} choose={select} />
        <div className="relative isolate mb-6 grid">
          {migration.map((item, i) => {
            const depth = (i - index + migration.length) % migration.length;
            return (
              <motion.div key={item.label} initial={false} aria-hidden={depth !== 0}
                animate={{ scale: 1 - depth * 0.055, y: depth * 11 }}
                transition={still ? { duration: 0 } : { type: 'spring', stiffness: 290, damping: 29 }}
                style={{ zIndex: migration.length - depth }}
                className="col-start-1 row-start-1 min-w-0 origin-bottom rounded-xl border border-ink-600 bg-ink-800 shadow-xl">
                {depth === 0 && (
                  <Terminal title={item.label + ' · example'} className="h-full min-h-56" lines={[
                    { cmd: item.cmd }, ...(item.lines ?? []).map(out => ({ out })),
                  ]} />
                )}
              </motion.div>
            );
          })}
        </div>
        <p aria-live="polite" className="min-h-14 text-ash-300">{step.detail}</p>
      </div>
    </Section>
  );
}

export function Machines() {
  const [environment, select] = useState(0);
  const target = environment ? 'prod-1' : 'stage-1';
  return (
    <Section id="machines" labelledBy="machines-title">
      <SectionTitle id="machines-title" className="text-center">Choose where your app builds and runs</SectionTitle>
      <Lede className="mx-auto mt-4 text-center">Offload Dockerfile builds to a dedicated Linux machine. Pin a stateless HTTP service to a different machine for staging or production, all in one Hoplet workspace.</Lede>
      <SpotlightCard className="relative mt-10 overflow-hidden rounded-3xl px-4 py-8 sm:p-12">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <span className="text-sm text-ash-400">Example deployment · shop/web</span>
          <Choices label="Example environment" items={['Staging', 'Production']} selected={environment} choose={select} />
        </div>
        <DeploymentRoute key={target} label="Deployment route" className="my-12 max-w-4xl" stops={[
          { icon: GitBranch, name: 'shop/web', role: 'Git source' },
          { icon: Cpu, name: 'build-1', role: 'Dockerfile build' },
          { icon: Box, name: 'shop/web', role: 'Registry image' },
          { icon: Server, name: target, role: 'HTTP runtime' },
        ]} />
        <pre aria-live="polite" className="mx-auto w-fit rounded-xl border border-ink-700 bg-ink-950 px-5 py-4 text-sm leading-6 whitespace-pre-wrap [overflow-wrap:anywhere]"><code><span className="text-ash-400">[services.web]</span>{'\n'}placement = {'{'} build = "build-1", run = <span className="text-term-ok">"{target}"</span> {'}'}</code></pre>
      </SpotlightCard>
      <div className="mt-4 text-center"><Link className={guide} href="/docs/platform/machines/">Set up build and run machines</Link></div>
    </Section>
  );
}

const recovery = [
  ['Export', 'download -f', 'Save your projects, apps, databases and secrets in one encrypted file. Keep the passphrase somewhere safe.'],
  ['Inspect', 'inspect', 'Check the snapshot against the destination to see what would change before writing any data.'],
  ['Restore', 'restore', 'The default merge adds missing resources and keeps existing ones. Users and paired devices stay with the destination.'],
];

// Interactive step rail inspired by React Bits Stepper — https://reactbits.dev/components/stepper
export function Recovery() {
  const still = useReducedMotion();
  const [index, select] = useState(0);
  const [, command, detail] = recovery[index];
  return (
    <Section id="recovery" labelledBy="recovery-title" className={split}>
      <div className="grid gap-4">
        <SectionTitle id="recovery-title">Recover on another server</SectionTitle>
        <Lede>Keep an encrypted snapshot off the server. If you lose the machine, install Hoplet on a new one and restore your projects from the file.</Lede>
        <p className="text-sm leading-relaxed text-ash-400">Snapshot export requires all apps to build and run locally. Remote machine assignments block export.</p>
        <Link className={guide} href="/docs/operations/snapshots/">Read the recovery guide</Link>
      </div>
      <div className="min-w-0">
        <div role="group" aria-label="Snapshot example" className="relative grid grid-cols-3">
          <div aria-hidden className="absolute inset-x-[16.67%] top-8 h-px bg-ink-600">
            <motion.div initial={false} animate={{ scaleX: index / 2 }} transition={{ duration: still ? 0 : 0.35 }}
              className="h-full origin-left bg-paper" />
          </div>
          {recovery.map(([label], i) => {
            const Icon = [Archive, FileSearch, HardDriveDownload][i];
            return (
              <button type="button" key={label} aria-pressed={index === i} onClick={() => select(i)}
                className="group relative grid justify-items-center gap-3 rounded-lg pb-3 text-sm font-medium text-ash-400 aria-pressed:text-paper">
                <span className="relative grid size-16 place-items-center rounded-full border border-ink-600 bg-ink-900 group-hover:border-ash-300">
                  {i === index && <motion.span layoutId="recovery-selection" transition={{ duration: still ? 0 : 0.3 }}
                    className="absolute inset-0 rounded-full bg-paper" />}
                  <Icon aria-hidden className="relative group-aria-pressed:text-ink-950" strokeWidth={1.5} size={26} />
                </span>
                {label}
              </button>
            );
          })}
        </div>
        <div aria-live="polite" className="mt-4 overflow-hidden rounded-2xl border border-ink-700 bg-ink-900">
          <motion.div key={index} initial={still ? false : { opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }}>
            <div className="flex items-center gap-3 border-b border-ink-700 px-5 py-4 text-sm">
              <Server size={17} aria-hidden /> {index ? 'New server' : 'Original server'}
              <span className="ml-auto text-ash-400">Example</span>
            </div>
            <div className="grid min-h-44 content-start gap-4 p-5">
              <code className="text-sm text-term-ok [overflow-wrap:anywhere]">hoplet snapshot --node {index ? 'new' : 'old'} {command} shop.enc</code>
              <p className="leading-relaxed text-ash-300">{detail}</p>
            </div>
          </motion.div>
        </div>
      </div>
    </Section>
  );
}

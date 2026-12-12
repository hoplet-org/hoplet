'use client';

import { useId, useState, type KeyboardEvent } from 'react';
import Link from 'next/link';
import { ArrowRight, Check, Copy, FileCode, Terminal, Workflow } from 'lucide-react';
import { Lede, Section, SectionTitle } from './section';
import { cn } from '@/lib/cn';

type Tone = 'cmd' | 'key' | 'str' | 'dim' | 'ok';

type CodeLine = {
  t: string;
  tone?: Tone;
};

type CodeTab = {
  id: string;
  label: string;
  copy?: string;
  copyLabel?: string;
  lines: CodeLine[];
};

const toneClass: Record<Tone, string> = {
  cmd: 'text-white',
  key: 'text-porcelain',
  str: 'text-mist-300',
  dim: 'text-mist-400',
  ok: 'text-sage',
};

const cliTabs: CodeTab[] = [
  {
    id: 'deploy',
    label: 'rig up',
    copy: 'rig up --node prod --wait-healthy',
    copyLabel: 'Copy deploy commands',
    lines: [
      { t: '$ rig up --node prod --wait-healthy', tone: 'cmd' },
      { t: '  building image locally (docker buildx)', tone: 'dim' },
      { t: '  uploading 2 changed layers', tone: 'dim' },
      { t: '  health check passed on :3000 (/health)', tone: 'dim' },
      { t: '✓ web live at https://acme.com', tone: 'ok' },
      { t: '  previous release kept for rig rollback', tone: 'dim' },
    ],
  },
  {
    id: 'debug',
    label: 'logs & exec',
    copy: 'rig logs acme/web --since 15m --grep error',
    copyLabel: 'Copy logs command',
    lines: [
      { t: '$ rig logs acme/web --since 15m --grep error', tone: 'cmd' },
      { t: '14:02:11 stderr  error: pool timeout on db:5432', tone: 'str' },
      { t: '' },
      { t: '$ rig exec acme/web', tone: 'cmd' },
      { t: 'root@api-91caec40:/app# uptime', tone: 'dim' },
      { t: '' },
      { t: '$ rig rollback acme/web', tone: 'cmd' },
      { t: '✓ rolled back to deployment 7b03e112', tone: 'ok' },
    ],
  },
  {
    id: 'ci',
    label: 'CI / JSON',
    copy: 'rig deploy acme/web --wait-healthy --timeout 10m',
    copyLabel: 'Copy CI deploy command',
    lines: [
      { t: '# Set RIG_URL and RIG_TOKEN in CI', tone: 'dim' },
      { t: '$ rig deploy acme/web --wait-healthy --timeout 10m', tone: 'cmd' },
      { t: '✓ deployment 91caec40 running (exit 0)', tone: 'ok' },
      { t: '' },
      { t: '$ rig apps ls --project acme --json', tone: 'cmd' },
      { t: '[{"name":"web","status":"running"}]', tone: 'str' },
    ],
  },
];

const mcpTabs: CodeTab[] = [
  {
    id: 'claude',
    label: 'Claude Code',
    copy: 'claude mcp add rig -- rig mcp',
    copyLabel: 'Copy Claude Code MCP command',
    lines: [
      { t: '$ claude mcp add rig -- rig mcp', tone: 'cmd' },
      { t: '' },
      { t: 'You: Why is the web app timing out?', tone: 'key' },
      { t: '  app_logs  { "app": "acme/web", "tail": 100 }', tone: 'dim' },
      { t: '  error: pool timeout on db:5432', tone: 'str' },
      { t: '' },
      { t: 'Agent: The app timed out waiting for a', tone: 'key' },
      { t: 'database connection. I’ll check Postgres next.', tone: 'key' },
    ],
  },
  {
    id: 'cursor',
    label: 'Cursor / JSON',
    copy: '{\n  "mcpServers": {\n    "rig": {\n      "command": "rig",\n      "args": ["mcp"]\n    }\n  }\n}',
    copyLabel: 'Copy MCP JSON config',
    lines: [
      { t: '{', tone: 'str' },
      { t: '  "mcpServers": {', tone: 'key' },
      { t: '    "rig": {', tone: 'key' },
      { t: '      "command": "rig",', tone: 'cmd' },
      { t: '      "args": ["mcp"]', tone: 'cmd' },
      { t: '    }', tone: 'str' },
      { t: '  }', tone: 'str' },
      { t: '}', tone: 'str' },
    ],
  },
  {
    id: 'guardrails',
    label: 'Guardrails',
    lines: [
      { t: 'Read logs without granting deploy access', tone: 'cmd' },
      { t: '  Use a Viewer token for troubleshooting.', tone: 'dim' },
      { t: '' },
      { t: 'Review configuration changes', tone: 'cmd' },
      { t: '  Enable approval for MCP plans.', tone: 'dim' },
      { t: '  The agent proposes a change with rig_plan_config.', tone: 'str' },
      { t: '  You review it before Rig applies it.', tone: 'str' },
    ],
  },
];

const exampleConfig = `version = 2

[project]
name = "acme"
server = "prod"

[services.web]
source = "./apps/web"
memory = { high = "256M", max = "512M" }

[services.web.env]
DATABASE_URL = "\${databases.db.url}"
STRIPE_KEY = "vault:STRIPE_KEY"

[databases.db]
engine = "postgres"
version = "16"
memory = "512M"`;

const tomlTabs: CodeTab[] = [
  {
    id: 'file',
    label: 'rig.toml',
    copy: exampleConfig,
    copyLabel: 'Copy rig.toml example',
    lines: exampleConfig.split('\n').map(t => ({ t, tone: t.startsWith('[') ? 'cmd' : 'str' })),
  },
  {
    id: 'plan',
    label: 'rig plan',
    copy: 'rig plan',
    copyLabel: 'Copy rig plan command',
    lines: [
      { t: '$ rig plan', tone: 'cmd' },
      { t: 'project acme · rev 4 → proposed', tone: 'dim' },
      { t: '' },
      { t: '  + databases.db   postgres 16 (512M)', tone: 'ok' },
      { t: '  ~ services.web   memory.max 256M → 512M', tone: 'key' },
      { t: '  ~ services.web   env.STRIPE_KEY → vault:STRIPE_KEY', tone: 'key' },
      { t: '' },
      { t: 'RAM budget: 1.21 GiB / 2.00 GiB (within limit)', tone: 'str' },
      { t: 'run `rig apply` to reconcile', tone: 'dim' },
    ],
  },
];

const tomlCommands = [
  { cmd: 'rig init', note: 'Detect framework and generate rig.toml' },
  { cmd: 'rig plan', note: 'Check changes, memory use and conflicts' },
  { cmd: 'rig apply', note: 'Apply the proposed changes' },
  { cmd: 'rig drift', note: 'Check for changes made outside rig.toml' },
];

function CodePanel({
  tabs,
  ariaLabel,
  minHeight = 'min-h-[228px]',
}: {
  tabs: CodeTab[];
  ariaLabel: string;
  minHeight?: string;
}) {
  const [active, setActive] = useState(tabs[0].id);
  const [copied, setCopied] = useState(false);
  const base = useId();
  const current = tabs.find((t) => t.id === active) ?? tabs[0];

  function onTabKey(e: KeyboardEvent<HTMLDivElement>) {
    const idx = tabs.findIndex((t) => t.id === active);
    let next = -1;
    if (e.key === 'ArrowRight') next = (idx + 1) % tabs.length;
    if (e.key === 'ArrowLeft') next = (idx - 1 + tabs.length) % tabs.length;
    if (e.key === 'Home') next = 0;
    if (e.key === 'End') next = tabs.length - 1;
    if (next < 0) return;
    e.preventDefault();
    setActive(tabs[next].id);
    setCopied(false);
    document.getElementById(`${base}-tab-${tabs[next].id}`)?.focus();
  }

  async function copySnippet() {
    if (!current.copy) return;
    try {
      await navigator.clipboard.writeText(current.copy);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard unavailable in restricted contexts.
    }
  }

  return (
    <div className="min-w-0 overflow-hidden rounded-lg border border-basalt-700 bg-basalt-950">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-basalt-700 bg-basalt-900/80 px-2.5 py-2">
        <div
          role="tablist"
          aria-label={ariaLabel}
          onKeyDown={onTabKey}
          className="flex flex-wrap items-center gap-1"
        >
          {tabs.map((tab) => {
            const selected = tab.id === current.id;
            return (
              <button
                key={tab.id}
                id={`${base}-tab-${tab.id}`}
                role="tab"
                type="button"
                aria-selected={selected}
                aria-controls={`${base}-panel`}
                tabIndex={selected ? 0 : -1}
                onClick={() => {
                  setActive(tab.id);
                  setCopied(false);
                }}
                className={cn(
                  'rounded-md border px-2.5 py-1 font-mono text-[12px] leading-none transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-porcelain',
                  selected
                    ? 'border-basalt-600 bg-basalt-800 text-white'
                    : 'border-transparent text-mist-400 hover:text-porcelain',
                )}
              >
                {tab.label}
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-2.5 pl-1">
          {current.copy && (
            <button
              type="button"
              onClick={copySnippet}
              aria-label={current.copyLabel ?? `Copy ${current.label}`}
              className="inline-flex items-center gap-1 rounded-md border border-basalt-700 bg-basalt-950 px-2 py-1 font-mono text-[11px] text-mist-300 transition-colors duration-150 hover:border-basalt-600 hover:text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-porcelain"
            >
              {copied ? <Check size={12} aria-hidden /> : <Copy size={12} aria-hidden />}
              <span>{copied ? 'Copied' : 'Copy'}</span>
            </button>
          )}
        </div>
      </div>

      <div
        id={`${base}-panel`}
        role="tabpanel"
        aria-labelledby={`${base}-tab-${current.id}`}
        className="min-w-0"
      >
        <pre
          className={cn(
            minHeight,
            'overflow-x-auto px-4 py-4 font-mono text-[12.5px] leading-[1.7] sm:px-5 sm:text-[13px]',
          )}
        >
          {current.lines.map((line, i) => (
            <span key={i} className={cn('block whitespace-pre', toneClass[line.tone ?? 'str'])}>
              {line.t || ' '}
            </span>
          ))}
        </pre>
      </div>
    </div>
  );
}

const docLinkCls =
  'group inline-flex items-center gap-1.5 font-mono text-[12.5px] text-porcelain transition-colors duration-150 hover:text-white focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-porcelain';

export function WaysIn() {
  return (
    <Section labelledBy="ways-title">
      <div className="flex flex-col gap-4">
        <SectionTitle id="ways-title">From your terminal or your coding agent</SectionTitle>
        <Lede>Deploy with <code>rig up</code> or connect your agent with <code>rig mcp</code>.</Lede>
      </div>

      <div className="mt-12 overflow-hidden rounded-xl border border-basalt-700 bg-basalt-900">
        <div className="grid grid-cols-1 divide-y divide-basalt-700 lg:grid-cols-2 lg:divide-x lg:divide-y-0">
          <article className="flex min-w-0 flex-col justify-between gap-6 p-5 sm:p-7">
            <div className="flex flex-col gap-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2.5">
                  <Terminal size={17} strokeWidth={1.7} aria-hidden className="shrink-0 text-porcelain" />
                  <h3 className="font-display text-[22px] leading-tight font-semibold tracking-[-0.01em] text-white">
                    rig CLI
                  </h3>
                </div>
                <span className="rounded border border-basalt-700 bg-basalt-950 px-2 py-0.5 font-mono text-[11px] text-mist-300">
                  terminal &amp; CI
                </span>
              </div>
              <p className="text-[15px] leading-relaxed text-mist-300">
                Deploy a local folder with <code>rig up</code>. If the release fails, check the logs or open a shell in the container.
              </p>
              <CodePanel tabs={cliTabs} ariaLabel="CLI examples" />
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 border-t border-basalt-700 pt-4">
              <Link href="/docs/cli/" className={docLinkCls}>
                CLI reference
                <ArrowRight size={14} aria-hidden className="transition-transform duration-150 group-hover:translate-x-0.5" />
              </Link>
            </div>
          </article>

          <article className="flex min-w-0 flex-col justify-between gap-6 p-5 sm:p-7">
            <div className="flex flex-col gap-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2.5">
                  <Workflow size={17} strokeWidth={1.7} aria-hidden className="shrink-0 text-porcelain" />
                  <h3 className="font-display text-[22px] leading-tight font-semibold tracking-[-0.01em] text-white">
                    Built-in MCP server
                  </h3>
                </div>
                <span className="rounded border border-basalt-700 bg-basalt-950 px-2 py-0.5 font-mono text-[11px] text-mist-300">
                  rig mcp · 47 tools
                </span>
              </div>
              <p className="text-[15px] leading-relaxed text-mist-300">
                Ask Claude Code or Cursor to investigate a failed deploy. Your agent can read logs and propose changes for you to approve.
              </p>
              <CodePanel tabs={mcpTabs} ariaLabel="MCP server examples" />
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 border-t border-basalt-700 pt-4">
              <Link href="/docs/mcp/client-setup/" className={docLinkCls}>
                MCP setup
                <ArrowRight size={14} aria-hidden className="transition-transform duration-150 group-hover:translate-x-0.5" />
              </Link>
            </div>
          </article>
        </div>

        <article className="grid grid-cols-1 divide-y divide-basalt-700 border-t border-basalt-700 lg:grid-cols-[minmax(0,0.85fr)_minmax(0,1.15fr)] lg:divide-x lg:divide-y-0">
          <div className="flex min-w-0 flex-col justify-between gap-6 p-5 sm:p-7">
            <div className="flex flex-col gap-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2.5">
                  <FileCode size={17} strokeWidth={1.7} aria-hidden className="shrink-0 text-porcelain" />
                  <h3 className="font-display text-[22px] leading-tight font-semibold tracking-[-0.01em] text-white">
                    rig.toml
                  </h3>
                </div>
                <span className="rounded border border-basalt-700 bg-basalt-950 px-2 py-0.5 font-mono text-[11px] text-mist-300">
                  declarative spec
                </span>
              </div>
              <p className="text-[15px] leading-relaxed text-mist-300">
                Commit your service settings and database references alongside your code. The API key stays in Rig’s vault.
              </p>

              <dl className="divide-y divide-basalt-700 border-y border-basalt-700">
                {tomlCommands.map(({ cmd, note }) => (
                  <div
                    key={cmd}
                    className="grid grid-cols-1 gap-1 py-2.5 sm:grid-cols-[108px_minmax(0,1fr)] sm:items-baseline sm:gap-3"
                  >
                    <dt className="font-mono text-[12.5px] text-white">{cmd}</dt>
                    <dd className="text-[13.5px] leading-snug text-mist-300">{note}</dd>
                  </div>
                ))}
              </dl>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
              <Link href="/docs/cli/auth-and-contexts/#declarative-topology-rigtoml-v2" className={docLinkCls}>
                rig.toml docs
                <ArrowRight size={14} aria-hidden className="transition-transform duration-150 group-hover:translate-x-0.5" />
              </Link>
            </div>
          </div>

          <div className="min-w-0 bg-basalt-900/40 p-5 sm:p-7">
            <CodePanel tabs={tomlTabs} ariaLabel="rig.toml examples" minHeight="min-h-[300px]" />
          </div>
        </article>
      </div>
    </Section>
  );
}

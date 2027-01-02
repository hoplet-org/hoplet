import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import {
  buildServerInstallCommand,
  cliInstallCommand,
  CLI_ASSETS,
  DESKTOP_ASSETS,
  PRERELEASE_VERSION,
  serverArchiveAssets,
  validateDomain,
  type ServerCommandInput,
} from '../lib/downloads';

const PINNED = 'https://github.com/hoplet-org/hoplet/releases/download/v0.0.1-pre.1';

const base: ServerCommandInput = {
  channel: 'prerelease',
  mode: 'interactive',
  engine: 'auto',
  access: 'ask',
  domain: '',
  headless: false,
};

// The names the release workflow refuses to publish without. Every file the page links must be in it.
const requiredReleaseFiles = [
  ...readFileSync(new URL('../../scripts/release/check-assets.sh', import.meta.url), 'utf8')
    .match(/expected=\(([\s\S]*?)\n\)/)![1]
    .matchAll(/"([^"]+)"/g),
].map((m) => m[1].replace('${version}', PRERELEASE_VERSION));

test('prerelease installers are pinned to the tag and to --version', () => {
  expect(buildServerInstallCommand(base)).toEqual({
    command: `curl -fsSL ${PINNED}/install.sh | sudo bash -s -- --version ${PRERELEASE_VERSION}`,
    error: null,
  });
  expect(cliInstallCommand(false, 'prerelease')).toBe(
    `curl -fsSL ${PINNED}/install-cli.sh | sh -s -- --version ${PRERELEASE_VERSION}`,
  );
  expect(cliInstallCommand(true, 'prerelease')).toBe(
    `$env:HOPLET_VERSION = '${PRERELEASE_VERSION}'; irm ${PINNED}/install-cli.ps1 | iex`,
  );
});

test('a stable release keeps the latest links with no version pin', () => {
  const stable = { ...base, channel: 'stable' as const };
  expect(buildServerInstallCommand(stable).command).toBe(
    'curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh | sudo bash',
  );
  expect(cliInstallCommand(false, 'stable')).toBe(
    'curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.sh | sh',
  );
  expect(cliInstallCommand(true, 'stable')).toBe(
    'irm https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.ps1 | iex',
  );
});

test('unattended installs never run without an explicit access choice', () => {
  const result = buildServerInstallCommand({ ...base, mode: 'unattended' });
  expect(result.command).toBeNull();
  expect(result.error).toMatch(/access choice/);
});

test('unattended installs with an access choice pass --yes and never drop to plain HTTP', () => {
  for (const [access, flags] of [
    ['tailscale', '--tls tailscale --access tailscale'],
    ['lan', '--tls internal --access lan'],
  ] as const) {
    const { command } = buildServerInstallCommand({ ...base, mode: 'unattended', access });
    expect(command).toContain(`--version ${PRERELEASE_VERSION} --yes ${flags}`);
    expect(command).not.toContain('--tls off');
  }
});

test('the domain is only in the command when it is valid', () => {
  const bad = buildServerInstallCommand({ ...base, access: 'domain', domain: 'hoplet.example.com; rm -rf /' });
  expect(bad.command).toBeNull();
  expect(bad.error).not.toBeNull();

  const good = buildServerInstallCommand({ ...base, access: 'domain', domain: 'Hoplet.Example.com' });
  expect(good.command).toContain('--domain hoplet.example.com --tls auto');
  expect(good.command).not.toContain('--access');

  // Without the domain access, the domain is not part of the command at all.
  expect(buildServerInstallCommand({ ...base, access: 'lan', domain: 'hoplet.example.com' }).command).not.toContain(
    '--domain',
  );
});

test('domain validation rejects IP addresses, shell characters, and bare names', () => {
  for (const bad of ['192.0.2.1', 'localhost', 'evil"quote.com', '$(whoami).example.com', '']) {
    expect(validateDomain(bad).valid, bad).toBe(false);
  }
  expect(validateDomain(' Hoplet.Example.com ')).toEqual({
    valid: true,
    hostname: 'hoplet.example.com',
    error: null,
  });
});

test('headless is opt-in and only adds --headless', () => {
  expect(buildServerInstallCommand(base).command).not.toContain('--headless');
  expect(buildServerInstallCommand({ ...base, headless: true, access: 'tailscale' }).command).toContain(
    `--version ${PRERELEASE_VERSION} --headless --tls tailscale --access tailscale`,
  );
});

test('every file the page links is in the release the workflow publishes', () => {
  for (const asset of [...DESKTOP_ASSETS, ...CLI_ASSETS]) {
    expect(requiredReleaseFiles, asset.name).toContain(asset.name);
  }
  for (const archive of serverArchiveAssets(PRERELEASE_VERSION)) {
    expect(requiredReleaseFiles, archive.name).toContain(archive.name);
  }
});

test('SSH only discards a previously entered domain', () => {
  const { command } = buildServerInstallCommand({ ...base, access: 'local', domain: 'old.example.com', mode: 'unattended' });
  expect(command).toContain('--yes --access local');
  expect(command).not.toMatch(/--domain|--tls|old.example.com/);
});

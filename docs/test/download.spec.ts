import { readFileSync } from 'node:fs';
import { expect, test, type Browser, type Page } from '@playwright/test';

const RELEASE_API = 'https://api.github.com/repos/hoplet-org/hoplet/releases/latest';
const DL_BASE = 'https://github.com/hoplet-org/hoplet/releases/latest/download';
const TAG_BASE = 'https://github.com/hoplet-org/hoplet/releases/download/v0.4.0';
const PINNED_BASE = 'https://github.com/hoplet-org/hoplet/releases/download/v0.0.1-pre.1';
const SHA = 'ab'.repeat(32);
const MB = 1024 * 1024;

// The files the release workflow refuses to publish without.
const RELEASE_FILES = [
  ...readFileSync(new URL('../../scripts/release/check-assets.sh', import.meta.url), 'utf8')
    .match(/expected=\(([\s\S]*?)\n\)/)![1]
    .matchAll(/"([^"]+)"/g),
]
  .map((m) => m[1].replace('${version}', '0.4.0'))
  .concat('SHA256SUMS');

const SIZES: Record<string, number> = {
  'hoplet-0.4.0-x86_64-linux.tar.gz': 18 * MB,
  'hoplet-cli-macos-arm64.tar.gz': 6 * MB,
  'hoplet-desktop-linux-x64.AppImage': 85 * MB,
};

const MOCK_RELEASE = {
  tag_name: 'v0.4.0',
  published_at: '2026-12-23T12:00:00Z',
  html_url: 'https://github.com/hoplet-org/hoplet/releases/tag/v0.4.0',
  assets: RELEASE_FILES.map((name) => ({
    name,
    size: SIZES[name] ?? 20 * MB,
    digest: `sha256:${SHA}`,
    browser_download_url: `${TAG_BASE}/${name}`,
  })),
};

async function clearReleaseCache(page: Page) {
  await page.addInitScript(() => {
    try {
      window.sessionStorage.removeItem('hoplet:latest-release:v2');
    } catch {
      // ignore
    }
  });
}

test('download page shows version and asset sizes when latest release exists', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) =>
    route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify(MOCK_RELEASE),
    }),
  );

  await page.goto('/download/');
  await expect(page.locator('main header')).toContainText('Latest release: v0.4.0, 23 December 2026');
  const files = page.locator('#files');
  await expect(files).toContainText('18.0 MB');
  await expect(files).toContainText('6.0 MB');
  await expect(files).toContainText('85.0 MB');

  // Every file people download is linked, at the address GitHub gave for it. The app fetches its own updates.
  const notForPeople = /^install|\.sha256$|\.app\.tar\.gz$|^latest\.json$/;
  for (const name of RELEASE_FILES.filter((f) => !notForPeople.test(f))) {
    await expect(files.locator(`a[href="${TAG_BASE}/${name}"]`), name).toHaveCount(1);
  }
});

test('a file missing from the release is not linked', async ({ page }) => {
  await clearReleaseCache(page);
  const missing = 'hoplet-desktop-windows-arm64-setup.exe';
  await page.route(RELEASE_API, (route) =>
    route.fulfill({
      json: { ...MOCK_RELEASE, assets: MOCK_RELEASE.assets.filter((a) => a.name !== missing) },
    }),
  );
  await page.goto('/download/');
  await expect(page.locator('#files')).toContainText('.exe not available');
  await page.getByRole('radio', { name: 'Windows' }).click();
  await page.getByRole('radio', { name: 'ARM64' }).click();
  await expect(page.locator('#desktop')).toContainText('Windows (ARM64) is not in this release.');
  await expect(page.locator(`a[href$="${missing}"]`)).toHaveCount(0);
});

test('a failed release lookup is retried after a minute', async ({ page }) => {
  await page.clock.install({ time: new Date('2026-12-25T10:00:00Z') });
  let calls = 0;
  await page.route(RELEASE_API, (route) => {
    calls += 1;
    return calls === 1 ? route.fulfill({ status: 500, body: 'err' }) : route.fulfill({ json: MOCK_RELEASE });
  });
  await page.goto('/download/');
  await expect.poll(() => page.evaluate(() => sessionStorage.getItem('hoplet:latest-release:v2'))).toContain('fallback');
  await page.clock.fastForward(61_000);
  await page.reload();
  await expect(page.locator('main header')).toContainText('Latest release: v0.4.0');
});

test('a stable release uses the latest links and no version pin', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) => route.fulfill({ json: MOCK_RELEASE }));

  await page.goto('/download/');
  await expect(page.locator('#server')).toContainText(
    'curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh | sudo bash',
  );
  await expect(page.locator('#server')).not.toContainText('--version');
  // The default OS depends on the browser, so pick each one explicitly.
  await page.getByRole('radio', { name: 'Windows' }).click();
  await expect(page.locator('#cli')).toContainText(
    'irm https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.ps1 | iex',
  );
  await page.getByRole('radio', { name: 'Linux' }).click();
  await expect(page.locator('#cli')).toContainText(
    'curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.sh | sh',
  );
});

test('without a stable release, installs use the pinned v0.0.1-pre.1 prerelease', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) =>
    route.fulfill({ status: 404, contentType: 'application/json', body: '{"message":"Not Found"}' }),
  );

  await page.goto('/download/');
  await expect(page.locator('main header')).toContainText(
    'No stable release yet. Installs use prerelease v0.0.1-pre.1.',
  );
  await expect(page.locator('#server')).toContainText(
    `curl -fsSL ${PINNED_BASE}/install.sh | sudo bash -s -- --version 0.0.1-pre.1`,
  );
  // Windows gets the environment form; Linux gets the flag form. Pick each explicitly.
  await page.getByRole('radio', { name: 'Windows' }).click();
  await expect(page.locator('#cli')).toContainText(
    `$env:HOPLET_VERSION = '0.0.1-pre.1'; irm ${PINNED_BASE}/install-cli.ps1 | iex`,
  );
  await page.getByRole('radio', { name: 'Linux' }).click();
  await expect(page.locator('#cli')).toContainText(
    `curl -fsSL ${PINNED_BASE}/install-cli.sh | sh -s -- --version 0.0.1-pre.1`,
  );
  await expect(page.locator('#files')).toContainText('All files in v0.0.1-pre.1');
  await expect(page.locator(`#files a[href="${PINNED_BASE}/hoplet-cli-linux-x64.tar.gz"]`)).toHaveCount(1);
  await expect(page.locator(`#files a[href="${PINNED_BASE}/hoplet-0.0.1-pre.1-x86_64-linux.tar.gz"]`)).toHaveCount(1);
  await expect(page.locator(`#files a[href="${PINNED_BASE}/hoplet-desktop-macos-arm64.dmg"]`)).toHaveCount(1);
  await expect(page.locator('a[href*="/releases/latest/download/"]')).toHaveCount(0);
});

test('a failed GitHub lookup still links the pinned prerelease', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) =>
    route.fulfill({ status: 403, contentType: 'application/json', body: '{"message":"rate limit"}' }),
  );

  await page.goto('/download/');
  await expect(page.locator('#server')).toContainText(
    `curl -fsSL ${PINNED_BASE}/install.sh | sudo bash -s -- --version 0.0.1-pre.1`,
  );
  await expect(page.locator('main header')).toContainText(
    'Could not check for a stable release. Installs use prerelease v0.0.1-pre.1.',
  );
  await expect(page.locator('main header')).not.toContainText('Latest release:');
  await expect(page.locator(`#files a[href="${PINNED_BASE}/hoplet-cli-linux-x64.tar.gz"]`)).toHaveCount(1);
  await expect(page.locator(`#files a[href="${PINNED_BASE}/hoplet-desktop-macos-arm64.dmg"]`)).toBeVisible();
  await expect(page.locator('a[href*="/releases/latest/download/"]')).toHaveCount(0);
});

test('server command builder uses real flags and blocks malicious domain input', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) => route.fulfill({ status: 500, body: 'err' }));

  await page.goto('/download/');
  const server = page.locator('#server');
  await expect(server.getByRole('radio', { name: 'Interactive' })).toBeChecked();

  // Arrow-key navigation inside Engine radiogroup: Auto -> Podman
  const autoRadio = server.getByRole('radio', { name: 'Auto' });
  await autoRadio.focus();
  await autoRadio.press('ArrowRight');
  await expect(server.getByRole('radio', { name: 'Podman' })).toBeChecked();
  await expect(server).toContainText('| sudo bash -s -- --version 0.0.1-pre.1 --podman');

  await server.getByRole('radio', { name: 'Tailscale' }).click();
  await expect(server).toContainText('--podman --tls tailscale --access tailscale');
  await expect(server).not.toContainText('--yes');

  await server.getByRole('radio', { name: 'LAN' }).click();
  await expect(server).toContainText('--podman --tls internal --access lan');

  await server.getByRole('radio', { name: 'Domain (HTTPS)' }).click();
  const input = server.getByLabel('Dashboard domain');

  for (const bad of [
    'hoplet.example.com; rm -rf /',
    '$(whoami).example.com',
    'evil"quote.com',
    '192.0.2.1',
  ]) {
    await input.fill(bad);
    await expect(server.getByRole('alert')).toBeVisible();
    await expect(server).not.toContainText('--domain');
    await expect(server).not.toContainText('rm -rf');
    await expect(server).not.toContainText('whoami');
    await expect(server.getByRole('button', { name: 'Copy server install command' })).toHaveCount(0);
  }

  await input.fill('Hoplet.Example.com');
  await expect(server).toContainText('--podman --domain hoplet.example.com --tls auto');
  await expect(server.getByRole('button', { name: 'Copy server install command' })).toBeVisible();
});

test('unattended installs need an explicit access choice and pass --yes', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) => route.fulfill({ status: 500, body: 'err' }));

  await page.goto('/download/');
  const server = page.locator('#server');

  // The default access is "Ask me", which needs questions. Unattended must not fall back to it.
  await server.getByRole('radio', { name: 'Unattended' }).click();
  await expect(server.getByRole('radio', { name: 'Ask me' })).toHaveCount(0);
  await expect(server.getByRole('alert')).toContainText('Unattended installs need an access choice');
  await expect(server).not.toContainText('--yes');
  await expect(server.getByRole('button', { name: 'Copy server install command' })).toHaveCount(0);

  await server.getByRole('radio', { name: 'LAN' }).click();
  await expect(server.getByRole('alert')).toHaveCount(0);
  await expect(server).toContainText('| sudo bash -s -- --version 0.0.1-pre.1 --yes --tls internal --access lan');
  await expect(server.getByRole('button', { name: 'Copy server install command' })).toBeVisible();
});

test('advanced headless adds --headless and says there is no dashboard', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) => route.fulfill({ status: 500, body: 'err' }));

  await page.goto('/download/');
  const server = page.locator('#server');
  await server.getByText('Advanced').click();
  await server.getByRole('checkbox', { name: 'Headless: API only, no browser dashboard' }).check();
  await expect(server).toContainText('| sudo bash -s -- --version 0.0.1-pre.1 --headless');
  await expect(server).toContainText('Headless installs the API without the browser dashboard.');
});

test('MCP install links encode valid configs without tokens', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) => route.fulfill({ status: 500, body: 'err' }));

  await page.goto('/download/');
  const section = page.locator('#ai-clients');

  // Remote buttons stay disabled until a valid server address is typed.
  await expect(section.getByRole('button', { name: /Add to Cursor/ })).toBeDisabled();
  await expect(section.getByRole('button', { name: /Add to Claude/ })).toBeDisabled();

  await section.getByRole('textbox', { name: 'Server address' }).fill('hoplet.example.com');
  await expect(section).toContainText('https://hoplet.example.com/mcp');

  const cursorHref = await section.getByRole('link', { name: 'Add to Cursor' }).getAttribute('href');
  expect(cursorHref).toMatch(/^cursor:\/\/anysphere\.cursor-deeplink\/mcp\/install\?name=hoplet&config=/);
  const cursorConfig = JSON.parse(
    atob(decodeURIComponent(new URL(cursorHref!).searchParams.get('config')!)),
  );
  expect(cursorConfig).toEqual({ url: 'https://hoplet.example.com/mcp' });
  expect(cursorHref!.toLowerCase()).not.toContain('token');

  const vscodeHref = await section.getByRole('link', { name: 'Add to VS Code', exact: true }).getAttribute('href');
  expect(vscodeHref).toMatch(/^vscode:mcp\/install\?/);
  const vscodePayload = JSON.parse(decodeURIComponent(vscodeHref!.split('?')[1]));
  expect(vscodePayload).toEqual({
    name: 'hoplet',
    type: 'http',
    url: 'https://hoplet.example.com/mcp',
  });

  const lmHref = await section.getByRole('link', { name: 'Add to LM Studio' }).getAttribute('href');
  const lmConfig = JSON.parse(
    atob(decodeURIComponent(new URL(lmHref!).searchParams.get('config')!)),
  );
  expect(lmConfig).toEqual({ url: 'https://hoplet.example.com/mcp' });

  const claudeHref = await section.getByRole('link', { name: 'Add to Claude' }).getAttribute('href');
  expect(claudeHref).toContain('connectorUrl=https%3A%2F%2Fhoplet.example.com%2Fmcp');

  await expect(section).toContainText('claude mcp add --transport http hoplet https://hoplet.example.com/mcp');
  await expect(section).toContainText('codex mcp add hoplet --url https://hoplet.example.com/mcp');
  await expect(section).toContainText('gemini mcp add --transport http hoplet https://hoplet.example.com/mcp');

  // Switch to local mode via arrow key.
  const hostedTab = section.getByRole('tab', { name: 'Hosted' });
  await hostedTab.focus();
  await hostedTab.press('ArrowRight');
  await expect(section.getByRole('tab', { name: 'On this computer' })).toHaveAttribute('aria-selected', 'true');
  await expect(section.getByRole('link', { name: 'Add to Claude' })).toHaveCount(0);

  const localCursorHref = await section.getByRole('link', { name: 'Add to Cursor' }).getAttribute('href');
  const localConfig = JSON.parse(
    atob(decodeURIComponent(new URL(localCursorHref!).searchParams.get('config')!)),
  );
  expect(localConfig).toEqual({ command: 'hoplet', args: ['mcp'] });
  await expect(section).toContainText('claude mcp add hoplet -- hoplet mcp');
});

const MAC_UA = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)';

/** Opens the page as another computer: user agent, Client Hints, GPU name and touch points. */
async function openAs(
  browser: Browser,
  ua: string,
  opts: { hints?: { platform: string; architecture: string }; gpu?: string; touch?: number; release?: boolean; status?: number } = {},
) {
  const context = await browser.newContext({ userAgent: ua });
  const page = await context.newPage();
  await page.addInitScript(({ hints, gpu, touch }) => {
    Object.defineProperty(navigator, 'userAgentData', {
      configurable: true,
      value: hints && { platform: hints.platform, getHighEntropyValues: async () => hints },
    });
    Object.defineProperty(navigator, 'maxTouchPoints', { configurable: true, value: touch ?? 0 });
    WebGLRenderingContext.prototype.getParameter = () => gpu ?? 'Apple GPU';
  }, opts);
  await page.route(RELEASE_API, (route) =>
    opts.release ? route.fulfill({ json: MOCK_RELEASE }) : route.fulfill({ status: opts.status ?? 500, body: '{}' }),
  );
  await page.goto('/download/');
  return page;
}

test('Safari on a Mac offers both chips instead of guessing', async ({ browser }) => {
  const page = await openAs(browser, `${MAC_UA} AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15`);
  const desktop = page.locator('#desktop');
  await expect(page.locator('#computer')).toContainText('Your browser hides which chip this Mac has');
  await expect(page.getByRole('radio', { name: 'macOS' })).toBeChecked();
  await expect(desktop.getByRole('link', { name: 'Download for macOS (Apple silicon)' })).toBeVisible();
  await expect(desktop.getByRole('link', { name: 'Download for macOS (Intel)' })).toBeVisible();

  // Nothing is preselected, but the chip choice still works from the keyboard.
  const apple = page.getByRole('radio', { name: 'Apple silicon' });
  await expect(apple).not.toBeChecked();
  await apple.focus();
  await apple.press('Space');
  await expect(desktop.getByRole('link', { name: 'Download for macOS (Intel)' })).toHaveCount(0);
  await page.context().close();
});

test('the exact file is offered when the browser reveals the computer', async ({ browser }) => {
  const chrome = 'AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36';
  const cases = [
    { ua: `${MAC_UA} ${chrome}`, hints: { platform: 'macOS', architecture: 'arm' }, os: 'macOS', label: 'macOS (Apple silicon)', file: 'macos-arm64.dmg' },
    { ua: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:140.0) Gecko/20100101 Firefox/140.0', gpu: 'Apple M1, or similar', os: 'macOS', label: 'macOS (Apple silicon)', file: 'macos-arm64.dmg' },
    { ua: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:140.0) Gecko/20100101 Firefox/140.0', gpu: 'Intel(R) HD Graphics, or similar', os: 'macOS', label: 'macOS (Intel)', file: 'macos-x64.dmg' },
    { ua: `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${chrome}`, os: 'Windows', label: 'Windows (x64)', file: 'windows-x64-setup.exe' },
    { ua: `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${chrome}`, hints: { platform: 'Windows', architecture: 'arm' }, os: 'Windows', label: 'Windows (ARM64)', file: 'windows-arm64-setup.exe' },
    { ua: `Mozilla/5.0 (X11; Linux x86_64) ${chrome}`, os: 'Linux', label: 'Linux (x64)', file: 'linux-x64.AppImage' },
  ];
  for (const c of cases) {
    const page = await openAs(browser, c.ua, { ...c, release: true });
    const href = `${TAG_BASE}/hoplet-desktop-${c.file}`;
    await expect(page.locator('main header').getByRole('link', { name: `Desktop app for ${c.label}` })).toHaveAttribute('href', href);
    await expect(page.getByRole('radio', { name: c.os })).toBeChecked();
    await expect(page.locator('#desktop').getByRole('link', { name: `Download for ${c.label}` })).toHaveAttribute('href', href);
    await expect(page.locator('#desktop')).toContainText(SHA);
    await expect(page.locator('#cli')).toContainText(c.os === 'Windows' ? 'install-cli.ps1 | iex' : 'install-cli.sh | sh');
    await page.context().close();
  }
});

test('phones and iPads are told to open the page on a computer', async ({ browser }) => {
  for (const [ua, touch] of [
    ['Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1', 5],
    [`${MAC_UA} AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15`, 5],
  ] as const) {
    const page = await openAs(browser, ua, { touch });
    await expect(page.locator('#computer')).toContainText('These run on a computer.');
    await expect(page.locator('main header').getByRole('link', { name: 'Get the desktop app' })).toHaveAttribute('href', '#computer');
    await page.context().close();
  }
});

test('download page has no horizontal overflow at 320px in both release states', async ({ page }) => {
  for (const status of [200, 404]) {
    await clearReleaseCache(page);
    await page.unrouteAll({ behavior: 'ignoreErrors' });
    await page.route(RELEASE_API, (route) =>
      route.fulfill(
        status === 200
          ? { status: 200, contentType: 'application/json', body: JSON.stringify(MOCK_RELEASE) }
          : { status: 404, contentType: 'application/json', body: '{}' },
      ),
    );
    await page.setViewportSize({ width: 320, height: 740 });
    await page.goto('/download/');
    await page.evaluate(() => document.fonts.ready);
    await expect
      .poll(() => page.evaluate(() => document.documentElement.scrollWidth), {
        message: `320px overflow for status ${status}`,
      })
      .toBeLessThanOrEqual(320);
  }
});

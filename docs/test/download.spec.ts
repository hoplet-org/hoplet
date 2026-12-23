import { expect, test, type Page } from '@playwright/test';

const RELEASE_API = 'https://api.github.com/repos/ksaurav24/hoplet/releases/latest';
const DL_BASE = 'https://github.com/ksaurav24/hoplet/releases/latest/download';

const MOCK_RELEASE = {
  tag_name: 'v0.4.0',
  published_at: '2026-12-23T12:00:00Z',
  html_url: 'https://github.com/ksaurav24/hoplet/releases/tag/v0.4.0',
  assets: [
    {
      name: 'hoplet-0.4.0-x86_64-linux.tar.gz',
      size: 18_874_368,
      browser_download_url: `${DL_BASE}/hoplet-0.4.0-x86_64-linux.tar.gz`,
    },
    {
      name: 'hoplet-0.4.0-aarch64-linux.tar.gz',
      size: 17_825_792,
      browser_download_url: `${DL_BASE}/hoplet-0.4.0-aarch64-linux.tar.gz`,
    },
    {
      name: 'hoplet-cli-macos-arm64.tar.gz',
      size: 6_291_456,
      browser_download_url: `${DL_BASE}/hoplet-cli-macos-arm64.tar.gz`,
    },
    {
      name: 'hoplet-desktop-macos-arm64.dmg',
      size: 24_117_248,
      browser_download_url: `${DL_BASE}/hoplet-desktop-macos-arm64.dmg`,
    },
    {
      name: 'hoplet-desktop-windows-x64-setup.exe',
      size: 22_020_096,
      browser_download_url: `${DL_BASE}/hoplet-desktop-windows-x64-setup.exe`,
    },
    {
      name: 'hoplet-desktop-linux-x64.AppImage',
      size: 89_128_960,
      browser_download_url: `${DL_BASE}/hoplet-desktop-linux-x64.AppImage`,
    },
  ],
};

async function clearReleaseCache(page: Page) {
  await page.addInitScript(() => {
    try {
      window.sessionStorage.removeItem('hoplet:latest-release:v1');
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
  await expect(page.locator('main header')).toContainText('Latest release: v0.4.0');
  await expect(page.locator('#server')).toContainText('hoplet-0.4.0-x86_64-linux.tar.gz');
  await expect(page.locator('#server')).toContainText('18.0 MB');
  await expect(page.locator('#cli')).toContainText('6.0 MB');
  await expect(page.locator('#desktop')).toContainText('85.0 MB');
});

test('download page switches to source build when GitHub returns 404', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) =>
    route.fulfill({ status: 404, contentType: 'application/json', body: '{"message":"Not Found"}' }),
  );

  await page.goto('/download/');
  await expect(page.locator('main header')).toContainText('The first release is not out yet.');
  await expect(page.locator('#server')).toContainText('scripts/package.sh');
  await page.getByRole('button', { name: 'Podman' }).click();
  await expect(page.locator('#server')).toContainText('ENGINE=podman scripts/package.sh');
  await expect(page.locator('#cli')).toContainText('cargo install --path crates/hoplet-cli');
  await expect(page.locator('#desktop')).toContainText('pnpm --dir apps/desktop tauri:build');
  await expect(page.locator('a[href*="/releases/latest/download/"]')).toHaveCount(0);
});

test('download page keeps permanent links when GitHub API fails', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) =>
    route.fulfill({ status: 403, contentType: 'application/json', body: '{"message":"rate limit"}' }),
  );

  await page.goto('/download/');
  await expect(page.locator('#server')).toContainText(
    'curl -fsSL https://hoplet.sauravcodes.in/install.sh | sudo bash',
  );
  await expect(page.locator('main header')).not.toContainText('Latest release:');
  await expect(page.locator('main header')).not.toContainText('not out yet');
  await expect(
    page.locator(`a[href="${DL_BASE}/hoplet-cli-linux-x64.tar.gz"]`),
  ).toHaveCount(1);
  await expect(
    page.locator(`a[href="${DL_BASE}/hoplet-desktop-macos-arm64.dmg"]`).first(),
  ).toBeVisible();
});

test('server command builder uses real flags and blocks malicious domain input', async ({ page }) => {
  await clearReleaseCache(page);
  await page.route(RELEASE_API, (route) => route.fulfill({ status: 500, body: 'err' }));

  await page.goto('/download/');
  const server = page.locator('#server');

  // Arrow-key navigation inside Engine radiogroup: Auto -> Podman
  const autoRadio = server.getByRole('radio', { name: 'Auto' });
  await autoRadio.focus();
  await autoRadio.press('ArrowRight');
  await expect(server.getByRole('radio', { name: 'Podman' })).toBeChecked();
  await expect(server).toContainText('| sudo bash -s -- --podman');

  await server.getByRole('radio', { name: 'Tailscale' }).click();
  await expect(server).toContainText('--podman --tls tailscale --access tailscale');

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

test('OS detection handles Safari macOS without guessing, plus Windows and Linux', async ({ browser }) => {
  // 1. macOS Safari (no userAgentData) -> shows BOTH Apple silicon and Intel buttons
  const macCtx = await browser.newContext({
    userAgent:
      'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15',
  });
  const macPage = await macCtx.newPage();
  await macPage.addInitScript(() => {
    Object.defineProperty(navigator, 'userAgentData', { configurable: true, value: undefined });
  });
  await macPage.route(RELEASE_API, (route) => route.fulfill({ status: 500, body: 'err' }));
  await macPage.goto('/download/');
  await expect(macPage.locator('#desktop').getByRole('link', { name: /Download for macOS \(Apple silicon\)/ })).toBeVisible();
  await expect(macPage.locator('#desktop').getByRole('link', { name: /Download for macOS \(Intel\)/ })).toBeVisible();
  await expect(macPage.locator('#cli').getByRole('tab', { name: 'macOS / Linux' })).toHaveAttribute('aria-selected', 'true');
  await macCtx.close();

  // 2. macOS Chromium with Client Hints -> picks Apple silicon only
  const macArmCtx = await browser.newContext({
    userAgent:
      'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36',
  });
  const macArmPage = await macArmCtx.newPage();
  await macArmPage.addInitScript(() => {
    Object.defineProperty(navigator, 'userAgentData', {
      configurable: true,
      value: {
        platform: 'macOS',
        getHighEntropyValues: async () => ({ platform: 'macOS', architecture: 'arm' }),
      },
    });
  });
  await macArmPage.route(RELEASE_API, (route) => route.fulfill({ status: 500, body: 'err' }));
  await macArmPage.goto('/download/');
  await expect(macArmPage.locator('#desktop').getByRole('link', { name: /Download for macOS \(Apple silicon\)/ })).toBeVisible();
  await expect(macArmPage.locator('#desktop').getByRole('link', { name: /Download for macOS \(Intel\)/ })).toHaveCount(0);
  await macArmCtx.close();

  // 3. Windows x64 -> Windows CLI tab + Windows primary button
  const winCtx = await browser.newContext({
    userAgent:
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36',
  });
  const winPage = await winCtx.newPage();
  await winPage.addInitScript(() => {
    Object.defineProperty(navigator, 'userAgentData', { configurable: true, value: undefined });
  });
  await winPage.route(RELEASE_API, (route) => route.fulfill({ status: 500, body: 'err' }));
  await winPage.goto('/download/');
  await expect(winPage.locator('#cli').getByRole('tab', { name: 'Windows' })).toHaveAttribute('aria-selected', 'true');
  await expect(winPage.locator('#desktop').getByRole('link', { name: /Download for Windows \(x64\)/ })).toBeVisible();
  await winCtx.close();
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

import { expect, test } from '@playwright/test';

test('explore the server, product screenshots and deploy sources', async ({ page }) => {
  await page.goto('/');
  const stack = page.getByRole('button', { name: 'Spread server layers' });
  await stack.click();
  await expect(stack).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Pause animations' }).click();
  await expect(page.locator('.floating')).toHaveCSS('animation-play-state', 'paused');
  await page.getByRole('button', { name: 'Resume animations' }).click();

  await expect(page.getByRole('button', { name: 'Overview', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.capture img')).toHaveAttribute('src', '/product/overview.webp');
  for (const name of ['Databases', 'rig.toml', 'Catalog', 'Overview']) {
    const button = page.getByRole('button', { name, exact: true });
    await button.click();
    await expect(button).toHaveAttribute('aria-pressed', 'true');
    await expect(page.locator('.capture img')).toHaveJSProperty('naturalWidth', 1360);
  }
  await page.getByRole('button', { name: 'Expand screenshot' }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toBeHidden();

  await page.getByRole('tab', { name: 'Git repository' }).press('End');
  await expect(page.getByRole('tabpanel', { name: 'Running containers' })).toContainText('rig adopt --dry-run');
});

test('homepage fits narrow screens and honors reduced motion', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  await expect(page.locator('.floating')).toHaveCSS('animation-name', 'none');
  await page.evaluate(() => document.fonts.ready.then(() => true));
  for (const width of [320, 390, 768, 901, 960, 1440]) {
    await page.setViewportSize({ width, height: 850 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth), String(width)).toBeLessThanOrEqual(width);
    const lines = await page.locator('#hero-title').evaluate((heading) =>
      Math.round(heading.getBoundingClientRect().height / parseFloat(getComputedStyle(heading).lineHeight)),
    );
    expect(lines, `Hero at ${width}px`).toBeLessThanOrEqual(3);
  }
});

test('homepage highlights link to desktop, RAM, CLI and MCP', async ({ page }) => {
  await page.goto('/');
  const highlights = page.getByRole('navigation', { name: 'Rig highlights' });
  for (const href of ['#desktop', '#memory', '/docs/cli/', '/docs/mcp/']) {
    await expect(highlights.locator(`a[href="${href}"]`)).toBeVisible();
    if (href.startsWith('#')) {
      await expect(page.locator(href)).toBeVisible();
    } else {
      expect((await page.request.get(href)).ok()).toBe(true);
    }
  }
  await expect(page.getByRole('tabpanel', { name: 'rig up' })).toContainText('rig up --node prod');
  await expect(page.getByRole('tabpanel', { name: 'Claude Code' })).toContainText('rig mcp');
  await page.getByRole('tab', { name: 'Claude Code' }).press('ArrowRight');
  await expect(page.getByRole('tabpanel', { name: 'Cursor / JSON' })).toContainText('mcpServers');
  await page.getByRole('tab', { name: 'logs & exec' }).click();
  await expect(page.getByRole('tabpanel', { name: 'logs & exec' })).toContainText('rig logs');
  await expect(page.getByRole('tabpanel', { name: 'rig.toml' })).toContainText('${databases.db.url}');
});

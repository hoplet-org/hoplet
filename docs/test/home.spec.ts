import { expect, test } from '@playwright/test';

test('explore the server, product screenshots and deploy sources', async ({ page }) => {
  await page.goto('/');
  const example = page.locator('figure.deployment');
  await expect(example).toContainText('200 OK');
  await example.getByRole('button', { name: 'Check fails' }).click();
  await expect(example).toContainText('503 Unavailable');
  await expect(example).toContainText('keeps v1.4 online');
  await example.getByRole('button', { name: 'Check passes' }).click();
  await expect(example).toContainText('switches traffic to v1.5');

  await expect(page.getByRole('radio', { name: 'Overview', exact: true })).toBeChecked();
  await expect(page.locator('.capture img')).toHaveAttribute('src', '/product/overview.webp');
  for (const name of ['Databases', 'hoplet.toml', 'Catalog', 'Overview']) {
    const view = page.getByRole('radio', { name, exact: true });
    await page.locator('.gallery-bar label').filter({ hasText: name }).click();
    await expect(view).toBeChecked();
    await expect(page.locator('.capture img')).toHaveJSProperty('naturalWidth', 1360);
  }
  await page.getByRole('radio', { name: 'Overview' }).press('ArrowRight');
  await expect(page.getByRole('radio', { name: 'Catalog' })).toBeChecked();
  await page.getByRole('button', { name: 'Expand screenshot' }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  const preview = page.locator('.full-capture');
  expect(await preview.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
  await page.getByRole('button', { name: 'Zoom in' }).click();
  await page.getByRole('button', { name: 'Fit to screen' }).click();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'Expand screenshot' })).toBeFocused();
  await expect(page.getByRole('dialog')).toBeHidden();

  await expect(page.locator('.source-list li')).toHaveCount(7);
  await page.getByRole('link', { name: 'Containers already running' }).click();
  await expect(page).toHaveURL(/\/docs\/platform\/adopt-containers\/$/);
});

test('the server plot is drawn to scale at every size', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  const plot = page.locator('.plot');
  for (const gb of [1, 2, 4]) {
    await page.getByRole('button', { name: `${gb} GB`, exact: true }).click();
    const area = async (selector: string) => {
      const box = (await page.locator(selector).first().boundingBox())!;
      return box.width * box.height;
    };
    const total = await area('.plot');
    await expect.poll(async () => (await area('.plot-hoplet')) / total).toBeCloseTo(16.9 / (gb * 1024), 3);
    await expect.poll(async () => (await area('.plot-apps li')) / total).toBeCloseTo(256 / (gb * 1024), 1);
  }
  await expect(plot).toBeVisible();
});

test('the example agent change waits for a decision', async ({ page }) => {
  await page.goto('/');
  const plan = page.locator('.agent-plan');
  await plan.getByRole('button', { name: 'Approve change' }).click();
  await expect(plan.locator('.agent-result')).toBeFocused();
  await expect(plan).toContainText('Approved.');
  await plan.getByRole('button', { name: 'Start over' }).click();
  await expect(plan.getByRole('button', { name: 'Approve change' })).toBeFocused();
  await plan.getByRole('button', { name: 'Reject' }).click();
  await expect(plan).toContainText('Nothing changed on your server');
});

test('homepage fits narrow screens and honors reduced motion', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  await expect(page.locator('#hero-title')).toHaveCSS('animation-name', 'none');
  await page.evaluate(() => document.fonts.ready.then(() => true));
  for (const width of [320, 390, 768, 901, 960, 1440]) {
    await page.setViewportSize({ width, height: 850 });
    // Chromium can report the old layout for one frame after a resize.
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth), { message: String(width) }).toBeLessThanOrEqual(width);
    const lines = await page.locator('#hero-title').evaluate((heading) =>
      Math.round(heading.getBoundingClientRect().height / parseFloat(getComputedStyle(heading).lineHeight)),
    );
    expect(lines, `Hero at ${width}px`).toBeLessThanOrEqual(4);
  }
});

test('source setup is reachable and no unavailable installer is advertised', async ({ page }) => {
  for (const path of ['/', '/download/', '/docs/', '/docs/installation/']) {
    await page.goto(path);
    await expect(page.locator('body')).not.toContainText('releases/latest/download/install.sh');
  }
  await page.goto('/');
  await page.locator('.launch .launch-actions').getByRole('link', { name: 'Get Hoplet' }).click();
  await expect(page).toHaveURL(/\/download\/$/);
  await page.getByRole('button', { name: 'Podman' }).click();
  await expect(page.locator('main')).toContainText('ENGINE=podman scripts/package.sh');
  await page.getByRole('link', { name: 'Build from source guide' }).click();
  await expect(page.locator('#build-and-install-from-source')).toBeInViewport();
});

test('release pages fit narrow screens', async ({ page }) => {
  for (const path of ['/changelog/', '/download/']) {
    await page.goto(path);
    await page.evaluate(() => document.fonts.ready);
    for (const width of [320, 390, 768, 1440]) {
      await page.setViewportSize({ width, height: 844 });
      expect(await page.evaluate(() => document.documentElement.scrollWidth), path).toBeLessThanOrEqual(width);
      for (const code of await page.locator('main code').all()) {
        expect(await code.evaluate(el => el.scrollWidth <= el.clientWidth + 1), path).toBe(true);
      }
    }
  }
});

test('mobile navigation returns focus and identifies the current page', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/download/');
  const open = page.getByRole('button', { name: 'Open menu' });
  await open.click();
  const current = page.locator('header a[aria-current="page"]:visible');
  await expect(current).toHaveAttribute('href', '/download/');
  await current.focus();
  await page.keyboard.press('Escape');
  await expect(open).toBeFocused();
  await expect(open).toHaveAttribute('aria-expanded', 'false');
});

test('workflow commands match the clipboard and report denied access', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: (text: string) => { document.body.dataset.copied = text; } },
    });
  });
  await page.getByRole('tab', { name: 'hoplet up' }).press('ArrowRight');
  await page.getByRole('button', { name: 'Copy logs command' }).click();
  await expect(page.locator('body')).toHaveAttribute('data-copied', 'hoplet logs acme/web --since 15m --grep error');
  await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', { value: undefined }));
  await page.getByRole('button', { name: 'Copy MCP command' }).click();
  await expect(page.locator('#agents p').filter({ hasText: 'Copy failed.' })).toBeVisible();
  await page.getByRole('tab', { name: 'hoplet.toml', exact: true }).click();
  await expect(page.getByRole('tabpanel', { name: 'hoplet.toml' })).toContainText('${databases.db.url}');
});

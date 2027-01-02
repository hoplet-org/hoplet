import { expect, test } from '@playwright/test';

test('explore the health check example and deploy sources', async ({ page }) => {
  await page.goto('/');
  const example = page.locator('figure.deployment');
  await expect(example).toContainText('200 OK');
  await example.getByRole('button', { name: 'Check fails' }).click();
  await expect(example).toContainText('503 Unavailable');
  await expect(example).toContainText('keeps v1.4 online');
  await example.getByRole('button', { name: 'Check passes' }).click();
  await expect(example).toContainText('switches traffic to v1.5');

  await expect(page.locator('.source-list li')).toHaveCount(7);
  const binary = page.locator('.source-list').getByRole('link', { name: 'Compiled binary' });
  await binary.focus();
  await expect(page.locator('.source-detail')).toContainText('hoplet up ./target/release/api');
  // Focus pauses the rotation, so the choice is still there after the next change was due.
  await page.waitForTimeout(6500);
  await expect(binary).toHaveAttribute('data-active', 'true');
  const outcome = page.locator('.source-results [data-active]');
  await expect(outcome).toHaveText('Live app');
  await page.getByRole('link', { name: 'Compose file', exact: true }).focus();
  await expect(outcome).toHaveText('App stack');
  const containers = page.getByRole('link', { name: 'Running containers' });
  await containers.focus();
  await expect(outcome).toHaveText('Migration plan');
  await containers.click();
  await expect(page).toHaveURL(/\/docs\/platform\/adopt-containers\/$/);
});

test('the laptop opens on scroll, and is a plain screenshot with reduced motion', async ({ page }) => {
  await page.goto('/');
  const shots = page.locator('.launch img[src="/product/dashboard.webp"]');
  await expect(page.locator('.launch img:visible')).toHaveCount(1);
  await expect(shots.last()).toHaveJSProperty('naturalWidth', 2400);
  const closed = (await shots.last().boundingBox())!.height;
  await page.evaluate(() => scrollTo({ top: 600, behavior: 'instant' }));
  await expect.poll(async () => (await shots.last().boundingBox())!.height).toBeGreaterThan(closed * 1.3);

  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.reload();
  await expect(page.locator('.launch img:visible')).toHaveCount(1);
  await expect(shots.first()).toBeVisible();
});

test('the hero words speed up on hover and ease back without a jump', async ({ page, isMobile }) => {
  test.skip(isMobile, 'There is no hover on touch screens');
  await page.goto('/');
  const words = page.locator('#hero-title canvas + span');
  const width = () => words.evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).a);
  await words.hover();
  await expect.poll(width).toBeLessThan(0.955);
  await words.evaluate((el) => {
    el.parentElement!.addEventListener('mouseleave', () => {
      const seen: number[] = [];
      const start = performance.now();
      const sample = () => {
        seen.push(new DOMMatrix(getComputedStyle(el).transform).a);
        if (performance.now() - start < 1500) requestAnimationFrame(sample);
        else document.body.dataset.steps = JSON.stringify(seen);
      };
      sample();
    });
  });
  await page.mouse.move(5, 5);
  await expect(page.locator('body')).toHaveAttribute('data-steps', /./);
  const seen: number[] = JSON.parse((await page.locator('body').getAttribute('data-steps'))!);
  expect(seen[0]).toBeLessThan(0.96);
  expect(seen.at(-1)).toBeCloseTo(1, 2);
  // Some frames on the way back: it eases rather than snapping.
  expect(seen.filter((a) => a > 0.955 && a < 0.995).length).toBeGreaterThan(3);
});

test('the changelog timeline links headings to their release', async ({ page }) => {
  await page.goto('/changelog/');
  const release = page.locator('[id="0.0.1-pre.1"]');
  await expect(release.getByRole('heading', { level: 2 })).toContainText('0.0.1-pre.1');
  await expect(release.getByRole('heading', { level: 3, name: 'Known limitations' })).toBeVisible();
  await expect(release.getByRole('heading', { level: 3, name: 'Added' })).toHaveCount(0);
});

test('Hoplet is one square of memory at every server size, and apps stop fitting', async ({ page }) => {
  await page.goto('/');
  const memory = page.locator('.memory');
  await memory.locator('.memory-grid').scrollIntoViewIfNeeded();
  // 256 + 128 + 64 MB of apps at about 17 MB a square.
  await expect(memory.locator('.memory-used')).toHaveCount(26);
  for (const [gb, squares] of [[1, 60], [2, 119], [4, 240]]) {
    await memory.getByRole('button', { name: `${gb} GB`, exact: true }).click();
    await expect(memory.locator('.memory-grid > span')).toHaveCount(squares);
    await expect(memory.locator('.memory-hoplet')).toHaveCount(1);
    expect((gb * 1024) / squares).toBeCloseTo(17, 0);
  }

  await memory.getByRole('button', { name: '1 GB', exact: true }).click();
  await expect(memory.getByRole('button', { name: 'Add Postgres, 256 MB' })).toBeDisabled();
  await memory.getByRole('button', { name: 'Remove all apps' }).click();
  await expect(memory.locator('.memory-used')).toHaveCount(0);
  await memory.getByRole('button', { name: 'Add Postgres, 256 MB' }).click();
  await expect(memory).toContainText('Room for 239 MB more');
  await expect(memory.getByRole('button', { name: 'Add Postgres, 256 MB' })).toBeDisabled();
});

test('the terminal types the command, then prints the result', async ({ page }) => {
  await page.goto('/');
  const terminal = page.getByRole('tabpanel', { name: 'hoplet up' }).locator('.terminal');
  await terminal.scrollIntoViewIfNeeded();
  const live = terminal.getByText('Live at https://acme.com');
  await expect(live).toHaveCSS('opacity', '0');
  const height = (await terminal.boundingBox())!.height;
  await expect(live).toHaveCSS('opacity', '1', { timeout: 15_000 });
  expect((await terminal.boundingBox())!.height).toBe(height);
});

test('the example agent creates a preview and moves on to a dry run', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/');
  const session = page.locator('.agent-session');
  await session.scrollIntoViewIfNeeded();
  await expect(session).toContainText('Thinking');
  await expect(session).toContainText('create_ephemeral_preview', { timeout: 15_000 });
  await expect(session.locator('.agent-transcript')).toContainText('remove the preview in two hours', { timeout: 12_000 });
  await expect(session).not.toContainText('Approve change');
  await expect(session).toContainText('discover_containers', { timeout: 12_000 });
  await session.getByRole('button', { name: 'Pause example' }).click();
  const beat = await session.getAttribute('data-beat');
  await page.waitForTimeout(3000);
  expect(await session.getAttribute('data-beat')).toBe(beat);
});

test('the example agent stands still with reduced motion', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  const session = page.locator('.agent-session');
  await expect(session.locator('.agent-transcript')).toContainText('remove the preview in two hours');
  await expect(session.getByRole('button')).toHaveCount(0);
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
    // Hydration can replace the heading mid-measurement, which reads as NaN, so retry.
    await expect.poll(() => page.locator('#hero-title').evaluate((heading) =>
      Math.round(heading.getBoundingClientRect().height / parseFloat(getComputedStyle(heading).lineHeight)),
    ), { message: `Hero at ${width}px` }).toBeLessThanOrEqual(4);
  }
});

test('get hoplet navigates to the download page with live install options', async ({ page }) => {
  await page.route('https://api.github.com/repos/hoplet-org/hoplet/releases/latest', (route) =>
    route.fulfill({ status: 500, body: 'error' }),
  );
  await page.goto('/');
  await page.locator('.launch .launch-actions').getByRole('link', { name: 'Get Hoplet' }).click();
  await expect(page).toHaveURL(/\/download\/$/);
  await page.getByRole('radio', { name: 'Podman' }).click();
  await expect(page.locator('#server')).toContainText('--podman');
  await page.getByRole('link', { name: 'Build from source' }).click();
  await expect(page.locator('#build-and-install-from-source')).toBeInViewport();
});

test('release pages fit narrow screens', async ({ page }) => {
  await page.route('https://api.github.com/repos/hoplet-org/hoplet/releases/latest', (route) =>
    route.fulfill({ status: 500, body: 'error' }),
  );
  for (const path of ['/changelog/', '/download/']) {
    await page.goto(path);
    await page.evaluate(() => document.fonts.ready);
    for (const width of [320, 390, 768, 1440]) {
      await page.setViewportSize({ width, height: 844 });
      expect(await page.evaluate(() => document.documentElement.scrollWidth), path).toBeLessThanOrEqual(width);
      const overflowing = await page.evaluate(() =>
        [...document.querySelectorAll('main code')]
          .filter((el) => el.scrollWidth > el.clientWidth + 1)
          .map((el) => el.textContent?.slice(0, 60)),
      );
      expect(overflowing, `${path} at ${width}px`).toEqual([]);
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

test('the catalog shows a working logo for each app', async ({ page }) => {
  await page.goto('/');
  const logos = page.locator('#free img[src^="/catalog-logos/"]');
  await expect(logos.first()).toBeAttached();
  const results = await logos.evaluateAll(async (images) => {
    const unique = new Map(images.map((image) => [image.getAttribute('src'), image as HTMLImageElement]));
    await Promise.all([...unique.values()].map((image) => {
      image.loading = 'eager';
      return image.decode();
    }));
    return unique.size;
  });
  await expect(page.locator('#free h3')).toContainText(`${results} apps`);
});

test('the bento demonstrates service independence without changing the hero', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#hero-title')).toHaveText('Deploy to your own server, light and fast');
  const features = page.locator('#features');
  await features.getByRole('button', { name: 'Stop Hoplet' }).click();
  await expect(features).toContainText('Hoplet is offline. Your app is still serving traffic.');
  await expect(features.getByText('200 OK', { exact: true })).toBeVisible();
  await features.getByRole('button', { name: 'Start Hoplet' }).click();
  await expect(features.getByRole('button', { name: 'Stop Hoplet' })).toBeVisible();
  await page.setViewportSize({ width: 320, height: 800 });
  await expect.poll(() => features.locator('.terminal, ol').evaluateAll((items) =>
    items.every((item) => item.scrollWidth <= item.clientWidth),
  )).toBe(true);
});

test('migration, placement and recovery examples follow the selected step', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  const migration = page.locator('#migration');
  await migration.getByRole('button', { name: 'Plan' }).click();
  await expect(migration).toContainText('hoplet migrate plan');
  await migration.getByRole('button', { name: 'Import data' }).click();
  await expect(migration).toContainText('hoplet db import');
  const machines = page.locator('#machines');
  for (const [label, host] of [['Production', 'prod-1'], ['Staging', 'stage-1']]) {
    await machines.getByRole('button', { name: label }).click();
    await expect(machines.locator('pre')).toContainText('run = "' + host + '"');
  }
  const recovery = page.locator('#recovery');
  for (const step of ['Inspect', 'Restore', 'Export']) {
    await recovery.getByRole('button', { name: step }).click();
    await expect(recovery).toContainText(step === 'Export' ? 'old download' : 'new ' + step.toLowerCase());
  }
  await page.setViewportSize({ width: 320, height: 800 });
  for (const section of [migration, machines, recovery]) {
    await expect.poll(() => section.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
  }
});

test('benchmark compares the same three platforms across metrics', async ({ page }) => {
  await page.goto('/');
  const metrics = page.locator('#memory dl');
  await metrics.scrollIntoViewIfNeeded();
  for (const [label, values] of [
    ['Idle RAM', ['80.3 MiB', '335.2 MiB', '639.8 MiB']],
    ['Idle CPU', ['0.22%', '0.93%', '7.83%']],
    ['Redeploy', ['2.78 s', '4.38 s', '7.08 s']],
    ['Throughput', ['12,307 req/s', '9,284 req/s', '10,329 req/s']],
  ] as const) {
    await page.getByRole('button', { name: label, exact: true }).click();
    await expect(metrics.locator('dd')).toHaveText([...values]);
  }
});

test('deployment route shows the production machine', async ({ page }) => {
  await page.goto('/');
  const machines = page.locator('#machines');
  await machines.getByRole('button', { name: 'Production' }).click();
  const route = machines.getByRole('list', { name: 'Deployment route' });
  await expect(route.getByText('prod-1')).toBeVisible();
  await expect(route.getByText('stage-1')).toHaveCount(0);
});

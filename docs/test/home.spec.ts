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
  await page.waitForTimeout(3500);
  await expect(binary).toHaveAttribute('data-active', 'true');
  await page.getByRole('link', { name: 'Running containers' }).click();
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
  await memory.scrollIntoViewIfNeeded();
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

test('the example agent plays by itself, gets approved and loops', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/');
  const session = page.locator('.agent-session');
  await session.scrollIntoViewIfNeeded();
  await expect(session).toContainText('Thinking');
  await expect(session).toContainText('hoplet_plan_config', { timeout: 15_000 });
  await expect(session).toContainText('Approve change', { timeout: 15_000 });
  // Nothing is applied before the approval.
  await expect(session).not.toContainText('hoplet_apply_config');
  await expect(session).toContainText('You approved this');
  await expect(session).toContainText('Applied as revision 5');
  await expect(session).toContainText('The last deploy of acme/api failed', { timeout: 15_000 });
  await expect(session).not.toContainText('You approved this');

  await session.getByRole('button', { name: 'Pause example' }).click();
  const beat = await session.getAttribute('data-beat');
  await page.waitForTimeout(3000);
  expect(await session.getAttribute('data-beat')).toBe(beat);
});

test('the example agent stands still with reduced motion', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  const session = page.locator('.agent-session');
  await expect(session).toContainText('Applied as revision 5');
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

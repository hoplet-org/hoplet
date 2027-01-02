import { existsSync } from "node:fs";
import { expect, test } from '@playwright/test';
import { site } from '../lib/site';

test('analytics waits for permission and sends only campaign parameters on landing', async ({ page }) => {
  let loads = 0;
  // Serve the exported site under the production origin without contacting Google.
  await page.route('**/*', async (route) => {
    const url = new URL(route.request().url());
    if (url.origin === site.url) {
      const file = url.pathname.slice(1) + (url.pathname.endsWith("/") ? "index.html" : "");
      if (!existsSync("out/" + file)) return route.abort();
      return route.fulfill({ path: "out/" + file });
    }
    if (url.hostname === 'www.googletagmanager.com') {
      loads++;
      expect(url.searchParams.get('id')).toBe('G-R6HK7906YM');
      return route.fulfill({ contentType: 'application/javascript', body: '' });
    }
    return route.abort();
  });
  await page.goto(site.url + '/?utm_source=news&utm_medium=email&utm_campaign=launch&token=private#secret');
  const allow = page.getByRole('button', { name: 'Allow', exact: true });
  await expect(allow).toBeVisible();
  expect(loads).toBe(0);
  await page.getByRole('button', { name: 'Decline' }).click();
  await page.reload();
  const settings = page.getByRole('button', { name: 'Analytics settings' });
  await settings.click();
  expect(loads).toBe(0);
  await allow.click();
  await expect.poll(() => loads).toBe(1);
  const configs = await page.evaluate(() => {
    const data = (window as Window & { dataLayer?: ArrayLike<unknown>[] }).dataLayer ?? [];
    return data.filter((row) => row[0] === 'config').map((row) => row[2]);
  });
  expect(configs).toEqual([expect.objectContaining({
    page_location: site.url + '/?utm_source=news&utm_medium=email&utm_campaign=launch',
  })]);
  await expect(page.locator('link[rel=canonical]')).toHaveAttribute('href', site.url + '/');
  await settings.click();
  await page.getByRole('button', { name: 'Decline' }).click();
  await expect.poll(() => page.evaluate(() => localStorage.getItem('hoplet-site-analytics'))).toBe('no');
});

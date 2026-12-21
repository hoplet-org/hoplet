import { expect, test } from '@playwright/test';

const ALL_DOC_ROUTES = [
  '/docs/',
  '/docs/installation/',
  '/docs/quickstart/',
  '/docs/architecture/',
  '/docs/platform/',
  '/docs/platform/apps-and-deployments/',
  '/docs/platform/databases-and-backups/',
  '/docs/platform/domains-and-networking/',
  '/docs/platform/environment-and-secrets/',
  '/docs/platform/git-and-webhooks/',
  '/docs/platform/monitoring-and-alerts/',
  '/docs/platform/catalog/',
  '/docs/platform/dashboard-and-rbac/',
  '/docs/cli/',
  '/docs/cli/auth-and-contexts/',
  '/docs/cli/projects-and-apps/',
  '/docs/cli/deployments-and-logs/',
  '/docs/cli/env-and-databases/',
  '/docs/cli/admin-and-monitoring/',
  '/docs/mcp/',
  '/docs/mcp/client-setup/',
  '/docs/mcp/tools-reference/',
  '/docs/mcp/security-and-guardrails/',
  '/docs/operations/server-cli-and-config/',
  '/docs/operations/podman-and-docker/',
  '/docs/operations/troubleshooting/',
  '/docs/api/',
  '/docs/api/endpoints/',
];

test('introduction renders without horizontal overflow and displays main sections', async ({
  page,
}, info) => {
  await page.goto('/docs/');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(
    'Introduction',
  );
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth,
  );
  expect(overflow).toBe(false);

  if (info.project.name === 'mobile') {
    await page
      .getByRole('button', { name: 'Open Sidebar', exact: true })
      .click();
  }

  for (const section of [
    'Get started',
    'Platform',
    'CLI',
    'MCP Server',
    'Server & Operations',
    'REST API',
  ]) {
    await expect(page.getByText(section, { exact: true }).first()).toBeVisible();
  }
});

test('every documentation page resolves with status 200 and renders its title', async ({
  page,
  request,
}) => {
  for (const route of ALL_DOC_ROUTES) {
    const response = await request.get(route);
    expect(response.status(), route).toBe(200);
  }

  await page.goto('/docs/cli/');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(
    'CLI Overview & Global Flags',
  );

  await page.goto('/docs/mcp/tools-reference/');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(
    'MCP Tools Reference',
  );

  await page.goto('/docs/api/endpoints/');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(
    'Endpoints Reference',
  );
});

test('built static search finds CLI, MCP, and platform topics without leaking MDX JSX markup', async ({
  page,
  request,
}) => {
  const searchResponse = await request.get('/api/search');
  expect(searchResponse.status()).toBe(200);
  const searchPayload = (await searchResponse.json()) as {
    docs?: { docs?: Record<string, { id?: string; url?: string; content?: string }> };
  };
  const indexedDocs = Object.values(searchPayload.docs?.docs ?? {});
  expect(indexedDocs.length).toBeGreaterThan(0);

  const jsxLeakPattern =
    /<(?:Card|File|Cards|Files|Callout|RoleBadge)\b|<[A-Z][A-Za-z0-9]*\s+[a-zA-Z_-]+=|\b(?:href|title|description)=["']/;
  for (const doc of indexedDocs) {
    if (typeof doc.content !== 'string') continue;
    expect(doc.content, `JSX leak in ${doc.id ?? doc.url}`).not.toMatch(
      jsxLeakPattern,
    );
  }

  expect(
    indexedDocs.some(
      (doc) =>
        doc.url === '/docs/mcp#section-guide' &&
        typeof doc.content === 'string' &&
        doc.content.includes('MCP tools reference') &&
        doc.content.includes('Complete input schemas'),
    ),
  ).toBe(true);

  await page.goto('/docs/');
  await page
    .getByRole('button', { name: /Search/ })
    .first()
    .click();
  const input = page.getByRole('combobox');
  await input.fill('mcp');
  const options = page.getByRole('option');
  await expect(options.first()).toBeVisible();
  const optionTexts = await options.allTextContents();
  for (const text of optionTexts) {
    expect(text).not.toMatch(jsxLeakPattern);
    expect(text).not.toMatch(/\(\s*,/);
  }
  expect(
    optionTexts.some((text) => text.includes('MCP tools reference')),
  ).toBe(true);

  await input.fill('rollback_app');
  await expect(
    page
      .getByRole('option')
      .filter({ hasText: 'MCP Tools Reference' })
      .first(),
  ).toBeVisible();
});

test('MCP overview and tools reference document all 48 tools in sync with Rust registry', async ({
  page,
}) => {
  await page.goto('/docs/mcp/');
  await expect(page.getByText(/48 schema-validated tools/)).toBeVisible();
  await expect(page.getByText(/39 schema-validated tools/)).toHaveCount(0);

  await page.goto('/docs/mcp/tools-reference/');
  await expect(page.getByText(/exposes 48 tools/)).toBeVisible();

  const summaryRows = page.locator('table').first().locator('tbody tr');
  await expect(summaryRows).toHaveCount(48);

  for (const toolName of [
    'wake_app',
    'list_catalog',
    'list_previews',
    'create_preview',
    'delete_preview',
    'github_status',
    'list_github_repos',
    'list_github_branches',
  ]) {
    await expect(
      page.locator(`h3[id="${toolName}"]`),
      `missing heading anchor for ${toolName}`,
    ).toBeVisible();
  }
});

test('theme defaults to dark and toggles cleanly to light and back', async ({
  page,
}, info) => {
  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
  await page.goto('/docs/');
  await page.evaluate(() => localStorage.removeItem('theme'));
  await page.reload();
  await expect(page.locator('html')).toHaveClass(/dark/);

  if (info.project.name === 'mobile') {
    await page
      .getByRole('button', { name: 'Open Sidebar', exact: true })
      .click();
  }

  await page
    .getByRole('button', { name: 'Toggle color theme', exact: true })
    .first()
    .click();
  await expect(page.locator('html')).not.toHaveClass(/dark/);

  await page
    .getByRole('button', { name: 'Toggle color theme', exact: true })
    .first()
    .click();
  await expect(page.locator('html')).toHaveClass(/dark/);
});

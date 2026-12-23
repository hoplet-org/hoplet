#!/usr/bin/env node
// Validates Hoplet documentation completeness, Rust MCP registry synchronization,
// search index sanitization, and link/anchor integrity against the static export.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  parseRustMcpRegistry,
  renderMcpToolsReference,
} from './mcp-registry.mjs';

import { parseRustApi, renderApiReference } from './api-registry.mjs';
import { loadSections } from './agent-docs.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const docsRoot = path.resolve(__dirname, '..');
const repoRoot = path.resolve(docsRoot, '..');
const contentRoot = path.join(docsRoot, 'content', 'docs');
const outRoot = path.join(docsRoot, 'out');
const sourceOnly = process.argv.includes('--source-only');

function walk(dir, ext) {
  const results = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...walk(full, ext));
    } else if (!ext || full.endsWith(ext)) {
      results.push(full);
    }
  }
  return results;
}


const mdxFiles = walk(contentRoot, '.mdx');
console.log(`Checking ${mdxFiles.length} MDX documentation pages...`);

const allMdxText = mdxFiles
  .map((f) => fs.readFileSync(f, 'utf8'))
  .join('\n');

// 1. Verify MCP documentation is strictly synchronized with crates/hoplet-cli/src/mcp/tools.rs
const { tools } = parseRustMcpRegistry(repoRoot);
const toolNames = tools.map((t) => t.name);

const toolsRefPath = path.join(contentRoot, 'mcp', 'tools-reference.mdx');
const toolsRefActual = fs.readFileSync(toolsRefPath, 'utf8');
const toolsRefExpected = renderMcpToolsReference(tools);
if (toolsRefActual !== toolsRefExpected) {
  throw new Error(
    `MCP tools reference drift detected in ${path.relative(repoRoot, toolsRefPath)}.\n` +
      'Run `node docs/scripts/sync-mcp-reference.mjs` to regenerate from crates/hoplet-cli/src/mcp/tools.rs.',
  );
}

// Verify docs pages do not carry stale hardcoded MCP tool counts (excluding historical changelog entries)
const countCheckFiles = [
  ...walk(path.join(contentRoot, 'mcp'), '.mdx'),
  path.join(contentRoot, 'index.mdx'),
];
const countPattern = /\b(\d+)[-\s]+(?:schema-validated\s+)?(?:(?:Hoplet\s+)?MCP\s+)?tools?\b/gi;
for (const file of countCheckFiles) {
  const text = fs.readFileSync(file, 'utf8');
  for (const match of text.matchAll(countPattern)) {
    const found = Number.parseInt(match[1], 10);
    if (found !== tools.length) {
      throw new Error(
        `Stale MCP tool count "${match[0]}" in ${path.relative(repoRoot, file)} (expected ${tools.length}).`,
      );
    }
  }
}

const missingTools = toolNames.filter((t) => !allMdxText.includes(t));
if (missingTools.length > 0) {
  throw new Error(`Undocumented MCP tools: ${missingTools.join(', ')}`);
}
console.log(
  `✓ All ${tools.length} MCP tools, schemas, counts, and annotations are in sync with crates/hoplet-cli/src/mcp/tools.rs.`,
);

// 2. Verify the endpoint reference matches the Rust route handlers
const endpoints = parseRustApi(repoRoot);
const endpointsPath = path.join(contentRoot, 'api', 'endpoints.mdx');
if (fs.readFileSync(endpointsPath, 'utf8') !== renderApiReference(endpoints)) {
  throw new Error(
    `API endpoint drift detected in ${path.relative(repoRoot, endpointsPath)}.\n` +
      'Run `node docs/scripts/sync-api-reference.mjs` to regenerate it from crates/hoplet-server/src/routes.',
  );
}
console.log(`✓ All ${endpoints.length} API endpoints and roles are in sync with crates/hoplet-server/src/routes.`);

// 3. Verify every top-level CLI subcommand is documented
const commandEnum = fs
  .readFileSync(path.join(repoRoot, 'crates/hoplet-cli/src/commands/mod.rs'), 'utf8')
  .match(/pub enum Command \{([\s\S]*?)\n\}/)[1];
const expectedCliCommands = [...commandEnum.matchAll(/^ {4}([A-Z]\w*)\b/gm)].map(
  (m) => `hoplet ${m[1].replace(/([a-z])([A-Z])/g, '$1-$2').toLowerCase()}`,
);
if (expectedCliCommands.length < 40) {
  throw new Error(`Only found ${expectedCliCommands.length} CLI commands. Has the Command enum moved?`);
}
const missingCli = expectedCliCommands.filter((c) => !allMdxText.includes(c));
if (missingCli.length > 0) {
  throw new Error(`Undocumented CLI commands: ${missingCli.join(', ')}`);
}
console.log(`✓ All ${expectedCliCommands.length} CLI commands are documented.`);

// 4. Verify the catalog page lists every template
const catalog = JSON.parse(fs.readFileSync(path.join(repoRoot, 'packages/ui/src/lib/catalog.json'), 'utf8'));
const catalogPage = fs.readFileSync(path.join(contentRoot, 'platform', 'catalog.mdx'), 'utf8');
const missingTemplates = catalog.filter((t) => !catalogPage.includes(`| \`${t.id}\` |`)).map((t) => t.id);
if (missingTemplates.length > 0 || !catalogPage.includes(`one of ${catalog.length} ready-made apps`)) {
  throw new Error(`Catalog page is out of date. Expected ${catalog.length} apps, missing: ${missingTemplates.join(', ') || 'none'}`);
}

// 5. Verify the Markdown copies for agents contain no MDX components
for (const page of loadSections().flatMap((section) => section.pages)) {
  const prose = page.markdown.replace(/```[\s\S]*?```/g, '').replace(/`[^`\n]*`/g, '');
  const tag = prose.match(/<\/?[A-Z][A-Za-z]*/);
  if (tag) throw new Error(`Markdown copy of ${page.route} still contains ${tag[0]}. Teach scripts/agent-docs.mjs about it.`);
}
console.log(`✓ Catalog (${catalog.length} apps) and Markdown copies are clean.`);

if (sourceOnly) {
  console.log('✓ Source-only validation checks passed.');
  process.exit(0);
}

// 6. Verify all internal /docs/... links and #anchors resolve in the built static export
if (!fs.existsSync(outRoot)) {
  throw new Error(`Static export directory ${outRoot} does not exist. Run pnpm build first.`);
}

const linkPattern = /(?:[hH]ref(?:=|: )["']|\]\()(\/docs\/[^"')\s]*)/g;
const errors = [];
let checkedLinks = 0;

const siteFiles = ['app', 'components', 'lib'].flatMap((dir) => walk(path.join(docsRoot, dir), '.tsx').concat(walk(path.join(docsRoot, dir), '.ts')));

for (const file of [...mdxFiles, ...siteFiles]) {
  const text = fs.readFileSync(file, 'utf8');
  for (const match of text.matchAll(linkPattern)) {
    const rawHref = match[1];
    const [routePart, hashPart] = rawHref.split('#');
    const cleanRoute = routePart.endsWith('/') ? routePart : `${routePart}/`;
    const htmlFile = path.join(outRoot, cleanRoute, 'index.html');
    checkedLinks++;

    if (!fs.existsSync(htmlFile)) {
      errors.push(
        `${path.relative(docsRoot, file)}: broken route link "${rawHref}" (missing ${path.relative(docsRoot, htmlFile)})`,
      );
      continue;
    }

    if (hashPart) {
      const html = fs.readFileSync(htmlFile, 'utf8');
      if (!html.includes(`id="${hashPart}"`)) {
        errors.push(`${path.relative(docsRoot, file)}: broken anchor "#${hashPart}" in "${rawHref}"`);
      }
    }
  }
}

if (errors.length > 0) {
  console.error('Link validation errors:\n' + errors.join('\n'));
  process.exit(1);
}

console.log(`✓ All ${checkedLinks} internal /docs/... links and anchors resolved cleanly in out/.`);

// 7. Verify exported static search index contains no leaked MDX JSX tags/attributes
const searchExportPath = path.join(outRoot, 'api', 'search');
if (!fs.existsSync(searchExportPath)) {
  throw new Error(`Static search export ${searchExportPath} does not exist.`);
}

const searchExport = JSON.parse(fs.readFileSync(searchExportPath, 'utf8'));
const indexedDocs = Object.values(searchExport?.docs?.docs ?? {});
if (indexedDocs.length === 0) {
  throw new Error('Static search export contains no indexed documents.');
}

const jsxLeakPattern =
  /<(?:Card|File|Cards|Files|Callout|RoleBadge)\b|<[A-Z][A-Za-z0-9]*\s+[a-zA-Z_-]+=|\b(?:href|title|description)=["']/;
const leaks = [];
for (const doc of indexedDocs) {
  if (typeof doc?.content !== 'string') continue;
  if (jsxLeakPattern.test(doc.content)) {
    leaks.push(`${doc.id ?? doc.url}: ${doc.content.slice(0, 140)}`);
  }
}

const emptyRolePattern = /\(\s*,|\bRoleBadge\b/;
for (const doc of indexedDocs) {
  if (typeof doc?.content !== 'string') continue;
  if (emptyRolePattern.test(doc.content)) {
    leaks.push(`${doc.id ?? doc.url}: empty role/JSX artifact in "${doc.content.slice(0, 140)}"`);
  }
}

if (leaks.length > 0) {
  throw new Error(
    `MDX JSX leakage found in exported search index (${leaks.length} entries):\n` +
      leaks.slice(0, 10).join('\n'),
  );
}

const mcpGuideDoc = indexedDocs.find(
  (doc) =>
    doc?.url === '/docs/mcp#section-guide' &&
    typeof doc?.content === 'string' &&
    doc.content.includes('MCP tools') &&
    doc.content.includes('Every tool, its arguments'),
);
if (!mcpGuideDoc) {
  throw new Error(
    'Expected human-readable card title and description for /docs/mcp#section-guide in exported search index.',
  );
}

console.log(
  `✓ Exported search index (${indexedDocs.length} documents) contains no JSX leakage and preserves card titles/descriptions.`,
);

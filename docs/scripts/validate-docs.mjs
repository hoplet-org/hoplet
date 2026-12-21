#!/usr/bin/env node
// Validates Rig documentation completeness, Rust MCP registry synchronization,
// search index sanitization, and link/anchor integrity against the static export.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  parseRustMcpRegistry,
  renderMcpToolsReference,
} from './mcp-registry.mjs';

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

function sameSet(actual, expected) {
  if (actual.length !== expected.length) return false;
  const exp = new Set(expected);
  return actual.every((item) => exp.has(item));
}

function extractBacktickTools(line) {
  return [...line.matchAll(/`([a-z][a-z0-9_]+)`/g)].map((m) => m[1]);
}

const mdxFiles = walk(contentRoot, '.mdx');
console.log(`Checking ${mdxFiles.length} MDX documentation pages...`);

const allMdxText = mdxFiles
  .map((f) => fs.readFileSync(f, 'utf8'))
  .join('\n');

// 1. Verify MCP documentation is strictly synchronized with crates/rig-cli/src/mcp/tools.rs
const { tools } = parseRustMcpRegistry(repoRoot);
const toolNames = tools.map((t) => t.name);

const toolsRefPath = path.join(contentRoot, 'mcp', 'tools-reference.mdx');
const toolsRefActual = fs.readFileSync(toolsRefPath, 'utf8');
const toolsRefExpected = renderMcpToolsReference(tools);
if (toolsRefActual !== toolsRefExpected) {
  throw new Error(
    `MCP tools reference drift detected in ${path.relative(repoRoot, toolsRefPath)}.\n` +
      'Run `node docs/scripts/sync-mcp-reference.mjs` to regenerate from crates/rig-cli/src/mcp/tools.rs.',
  );
}

// Verify docs pages do not carry stale hardcoded MCP tool counts (excluding historical changelog entries)
const countCheckFiles = [
  ...walk(path.join(contentRoot, 'mcp'), '.mdx'),
  path.join(contentRoot, 'index.mdx'),
];
const countPattern = /\b(\d+)[-\s]+(?:schema-validated\s+)?(?:(?:Rig\s+)?MCP\s+)?tools?\b/gi;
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

// Verify security-and-guardrails.mdx annotation buckets match Rust TOOLS exactly
const guardrailsPath = path.join(contentRoot, 'mcp', 'security-and-guardrails.mdx');
const guardrailsLines = fs.readFileSync(guardrailsPath, 'utf8').split('\n');
const readOnlyLine = guardrailsLines.find((l) =>
  l.includes('Read-only (`readOnlyHint: true`, `destructiveHint: false`)'),
);
const nonDestructiveLine = guardrailsLines.find((l) =>
  l.includes('Additive / non-destructive writes (`readOnlyHint: false`, `destructiveHint: false`)'),
);
const destructiveLine = guardrailsLines.find((l) =>
  l.includes('Destructive writes (`readOnlyHint: false`, `destructiveHint: true`)'),
);
if (!readOnlyLine || !nonDestructiveLine || !destructiveLine) {
  throw new Error(
    `Could not locate annotation summary bullets in ${path.relative(repoRoot, guardrailsPath)}.`,
  );
}

const expectedReadOnly = tools.filter((t) => t.readOnly).map((t) => t.name);
const expectedNonDestructive = tools
  .filter((t) => !t.readOnly && !t.destructive)
  .map((t) => t.name);
const expectedDestructive = tools
  .filter((t) => !t.readOnly && t.destructive)
  .map((t) => t.name);

const actualReadOnly = extractBacktickTools(readOnlyLine);
const actualNonDestructive = extractBacktickTools(nonDestructiveLine);
const actualDestructive = extractBacktickTools(destructiveLine);

if (!sameSet(actualReadOnly, expectedReadOnly)) {
  throw new Error(
    `Read-only MCP tools mismatch in ${path.relative(repoRoot, guardrailsPath)}.\n` +
      `Expected: ${expectedReadOnly.join(', ')}\nActual:   ${actualReadOnly.join(', ')}`,
  );
}
if (!sameSet(actualNonDestructive, expectedNonDestructive)) {
  throw new Error(
    `Non-destructive write MCP tools mismatch in ${path.relative(repoRoot, guardrailsPath)}.\n` +
      `Expected: ${expectedNonDestructive.join(', ')}\nActual:   ${actualNonDestructive.join(', ')}`,
  );
}
if (!sameSet(actualDestructive, expectedDestructive)) {
  throw new Error(
    `Destructive write MCP tools mismatch in ${path.relative(repoRoot, guardrailsPath)}.\n` +
      `Expected: ${expectedDestructive.join(', ')}\nActual:   ${actualDestructive.join(', ')}`,
  );
}

const missingTools = toolNames.filter((t) => !allMdxText.includes(t));
if (missingTools.length > 0) {
  throw new Error(`Undocumented MCP tools: ${missingTools.join(', ')}`);
}
console.log(
  `✓ All ${tools.length} MCP tools, schemas, counts, and annotations are in sync with crates/rig-cli/src/mcp/tools.rs.`,
);

// 2. Verify every top-level CLI subcommand is documented
const expectedCliCommands = [
  'rig setup',
  'rig login',
  'rig logout',
  'rig context',
  'rig link',
  'rig init',
  'rig plan',
  'rig apply',
  'rig pull',
  'rig drift',
  'rig secrets',
  'rig previews',
  'rig config',
  'rig export',
  'rig cache',
  'rig open',
  'rig status',
  'rig network',
  'rig projects',
  'rig apps',
  'rig deploy',
  'rig up',
  'rig adopt',
  'rig start',
  'rig restart',
  'rig rollback',
  'rig stop',
  'rig deployments',
  'rig logs',
  'rig exec',
  'rig env',
  'rig domains',
  'rig db',
  'rig backup',
  'rig snapshot',
  'rig metrics',
  'rig top',
  'rig tokens',
  'rig devices',
  'rig members',
  'rig audit',
  'rig alerts',
  'rig webhook',
  'rig github',
  'rig completions',
  'rig mcp',
];
const missingCli = expectedCliCommands.filter((c) => !allMdxText.includes(c));
if (missingCli.length > 0) {
  throw new Error(`Undocumented CLI commands: ${missingCli.join(', ')}`);
}
console.log(`✓ All ${expectedCliCommands.length} CLI commands are documented.`);

if (sourceOnly) {
  console.log('✓ Source-only validation checks passed.');
  process.exit(0);
}

// 3. Verify all internal /docs/... links and #anchors resolve in the built static export
if (!fs.existsSync(outRoot)) {
  throw new Error(`Static export directory ${outRoot} does not exist. Run pnpm build first.`);
}

const linkPattern = /(?:href=["']|\]\()(\/docs\/[^"')\s]*)/g;
const errors = [];
let checkedLinks = 0;

for (const file of mdxFiles) {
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

// 4. Verify exported static search index contains no leaked MDX JSX tags/attributes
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
    doc.content.includes('MCP tools reference') &&
    doc.content.includes('Complete input schemas'),
);
if (!mcpGuideDoc) {
  throw new Error(
    'Expected human-readable card title and description for /docs/mcp#section-guide in exported search index.',
  );
}

console.log(
  `✓ Exported search index (${indexedDocs.length} documents) contains no JSX leakage and preserves card titles/descriptions.`,
);

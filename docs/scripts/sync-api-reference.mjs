#!/usr/bin/env node
// Regenerates docs/content/docs/api/endpoints.mdx from the Rust route handlers.
// Usage:
//   node scripts/sync-api-reference.mjs          # write synchronized MDX
//   node scripts/sync-api-reference.mjs --check  # exit 1 if MDX has drifted

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseRustApi, renderApiReference } from './api-registry.mjs';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const target = path.join(repoRoot, 'docs/content/docs/api/endpoints.mdx');
const checkOnly = process.argv.includes('--check');
const endpoints = parseRustApi(repoRoot);
const expected = renderApiReference(endpoints);

if (checkOnly) {
  const current = fs.existsSync(target) ? fs.readFileSync(target, 'utf8') : '';
  if (current !== expected) {
    console.error(
      `API reference drift detected in ${path.relative(repoRoot, target)}.\n` +
        'Run `node docs/scripts/sync-api-reference.mjs` to regenerate from Rust route handlers.',
    );
    process.exit(1);
  }
  console.log(`✓ ${path.relative(repoRoot, target)} is in sync with all ${endpoints.length} endpoints.`);
} else {
  fs.writeFileSync(target, expected);
  console.log(`✓ Wrote ${endpoints.length} endpoints to ${path.relative(repoRoot, target)}.`);
}

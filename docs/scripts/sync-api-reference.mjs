#!/usr/bin/env node
// Regenerates docs/content/docs/api/endpoints.mdx from the Rust route handlers.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseRustApi, renderApiReference } from './api-registry.mjs';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const target = path.join(repoRoot, 'docs/content/docs/api/endpoints.mdx');
const endpoints = parseRustApi(repoRoot);
fs.writeFileSync(target, renderApiReference(endpoints));
console.log(`✓ Wrote ${endpoints.length} endpoints to ${path.relative(repoRoot, target)}.`);

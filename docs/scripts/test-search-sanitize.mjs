#!/usr/bin/env node
// Unit tests for MDX search sanitization (docs/lib/search.ts and remarkStructure stringifier).
// Runs without mutating docs/.next, docs/.source, or docs/out.

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
import {
  buildSanitizedSearchIndex,
  formatCardSearchText,
  sanitizeSearchText,
  sanitizeStructuredData,
} from '../lib/search.ts';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const docsRoot = path.resolve(__dirname, '..');

// 1. Direct unit checks on docs/lib/search.ts
assert.equal(
  formatCardSearchText('MCP tools reference', 'Complete input schemas.'),
  'MCP tools reference — Complete input schemas.',
);

assert.equal(
  sanitizeSearchText(
    '<Card href="/docs/mcp/tools-reference/" title="MCP tools reference" description="Complete input schemas, annotations, and return structures for all 48 MCP tools." />',
  ),
  'MCP tools reference — Complete input schemas, annotations, and return structures for all 48 MCP tools.',
);

assert.equal(
  sanitizeSearchText('<File name="master.key (0600)" />'),
  'master.key (0600)',
);

assert.equal(
  sanitizeSearchText(
    'Secret values cannot be revealed through MCP. (<RoleBadge role="Viewer" />, readOnlyHint: true, destructiveHint: false)',
  ),
  'Secret values cannot be revealed through MCP. (Viewer, readOnlyHint: true, destructiveHint: false)',
);

assert.equal(
  sanitizeSearchText(
    'Every protected endpoint uses (`Auth<Viewer>`, `Auth<Developer>`) and `--context <NAME>` with limit <N> MB.',
  ),
  'Every protected endpoint uses (`Auth<Viewer>`, `Auth<Developer>`) and `--context <NAME>` with limit <N> MB.',
);

assert.equal(
  sanitizeSearchText(
    '<Card\n  href="/docs/mcp/client-setup/"\n  title="Client configuration"\n  description="Connect hoplet mcp to Claude Code."\n/>',
  ),
  'Client configuration — Connect hoplet mcp to Claude Code.',
);

const cleanedData = sanitizeStructuredData({
  headings: [{ id: 'section-guide', content: 'Section guide' }],
  contents: [
    {
      heading: 'section-guide',
      content:
        '<Card href="/docs/mcp/tools-reference/" title="MCP tools reference" description="Complete input schemas for all 48 MCP tools." />',
    },
    {
      heading: 'files',
      content: '<File name="hoplet.env" />',
    },
    {
      heading: 'role',
      content: '(<RoleBadge role="Admin" />, readOnlyHint: false)',
    },
  ],
});

assert.deepEqual(cleanedData.contents, [
  {
    heading: 'section-guide',
    content: 'MCP tools reference — Complete input schemas for all 48 MCP tools.',
  },
  {
    heading: 'files',
    content: 'hoplet.env',
  },
  {
    heading: 'role',
    content: '(Admin, readOnlyHint: false)',
  },
]);

const built = await buildSanitizedSearchIndex({
  path: 'mcp/index.mdx',
  url: '/docs/mcp',
  data: {
    title: 'MCP Overview & Architecture',
    description: 'Expose your Hoplet server via hoplet mcp.',
    structuredData: {
      headings: [{ id: 'section-guide', content: 'Section guide' }],
      contents: [
        {
          heading: 'section-guide',
          content:
            '<Card href="/docs/mcp/tools-reference/" title="MCP tools reference" description="All 48 MCP tools." />',
        },
      ],
    },
  },
});

assert.equal(
  built.structuredData.contents[0].content,
  'MCP tools reference — All 48 MCP tools.',
);
assert.ok(!built.structuredData.contents[0].content.includes('href='));
assert.ok(!built.structuredData.contents[0].content.includes('<Card'));

// 2. Verify remark-structure + sanitizeStructuredData over real docs/content/docs/mcp/index.mdx
const require = createRequire(path.join(docsRoot, 'package.json'));
const { structure } = require('fumadocs-core/mdx-plugins');
const mcpIndexMdx = fs.readFileSync(
  path.join(docsRoot, 'content', 'docs', 'mcp', 'index.mdx'),
  'utf8',
);
const rawStructured = structure(mcpIndexMdx);
const sanitizedMcp = sanitizeStructuredData(rawStructured);
const jsxLeakPattern =
  /<(?:Card|File|Cards|Files|Callout|RoleBadge)\b|<[A-Z][A-Za-z0-9]*\s+[a-zA-Z_-]+=|\b(?:href|title|description)=["']/;

for (const item of sanitizedMcp.contents) {
  assert.doesNotMatch(
    item.content,
    jsxLeakPattern,
    `Leaked JSX in sanitized MCP content: ${item.content}`,
  );
}

console.log('✓ All search sanitization unit tests passed.');

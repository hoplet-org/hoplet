import { loader } from 'fumadocs-core/source';
import { docs } from '../.source/server';

export const source = loader({
  baseUrl: '/docs',
  source: docs.toFumadocsSource(),
});

/** Plain Markdown twin of a docs page, written by scripts/agent-docs.mjs. */
export function markdownUrl(pageUrl: string) {
  return `${pageUrl.replace(/\/$/, '')}.md`;
}

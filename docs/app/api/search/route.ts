import { createFromSource } from 'fumadocs-core/search/server';
import { buildSanitizedSearchIndex } from '@/lib/search';
import { source } from '@/lib/source';

export const dynamic = 'force-static';
const search = createFromSource(source, {
  buildIndex: buildSanitizedSearchIndex,
});
export const GET = search.staticGET;

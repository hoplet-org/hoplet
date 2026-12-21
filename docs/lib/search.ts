import type { StructuredData } from 'fumadocs-core/mdx-plugins';
import type { AdvancedIndex } from 'fumadocs-core/search/server';

const CODE_SPAN_PATTERN = /(`+[^`]*`+)/g;
const CARD_SELF_CLOSING_PATTERN = /<Card\b([\s\S]*?)\/>/g;
const CARD_PAIRED_PATTERN = /<Card\b([\s\S]*?)>([\s\S]*?)<\/Card>/g;
const FILE_SELF_CLOSING_PATTERN = /<File\b([\s\S]*?)\/>/g;
const ROLE_BADGE_SELF_CLOSING_PATTERN = /<RoleBadge\b([\s\S]*?)\/>/g;
const GENERIC_JSX_SELF_CLOSING_PATTERN =
  /<[A-Z][A-Za-z0-9]*\b(\s+[\s\S]*?)\/>/g;
const GENERIC_JSX_OPEN_WITH_ATTRS_PATTERN =
  /<[A-Z][A-Za-z0-9]*\b(\s+[a-zA-Z_:][-a-zA-Z0-9_:.]*\s*=[\s\S]*?)>/g;
const GENERIC_JSX_CLOSE_PATTERN = /<\/[A-Z][A-Za-z0-9]*\s*>/g;

export interface SearchablePage {
  path: string;
  url: string;
  data: {
    title?: string;
    description?: string;
    structuredData?: StructuredData | (() => StructuredData | Promise<StructuredData>);
    load?: () => Promise<{ structuredData?: StructuredData }>;
  };
}

/**
 * Formats a Fumadocs `<Card>`'s human-readable title and description into
 * plain searchable text, keeping `href` purely as navigation metadata.
 */
export function formatCardSearchText(
  title?: string | null,
  description?: string | null,
  body?: string | null,
): string {
  const parts = [title, description, body]
    .map((part) => (typeof part === 'string' ? part.replace(/\s+/g, ' ').trim() : ''))
    .filter((part) => part.length > 0);
  return parts.join(' — ');
}

function decodeBasicEntities(value: string): string {
  return value
    .replace(/&quot;/g, '"')
    .replace(/&#39;|&apos;/g, "'")
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>');
}

function extractJsxStringAttr(attrs: string, name: string): string | undefined {
  const pattern = new RegExp(
    `(?:^|\\s)${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)'|\\{\\s*"([^"]*)"\\s*\\}|\\{\\s*'([^']*)'\\s*\\})`,
  );
  const match = attrs.match(pattern);
  if (!match) return undefined;
  const raw = match[1] ?? match[2] ?? match[3] ?? match[4];
  return raw === undefined ? undefined : decodeBasicEntities(raw);
}

function sanitizeNonCodeSegment(segment: string): string {
  let text = segment;

  text = text.replace(
    CARD_PAIRED_PATTERN,
    (_full, attrs: string, inner: string) =>
      formatCardSearchText(
        extractJsxStringAttr(attrs, 'title'),
        extractJsxStringAttr(attrs, 'description'),
        sanitizeNonCodeSegment(inner),
      ),
  );

  text = text.replace(CARD_SELF_CLOSING_PATTERN, (_full, attrs: string) =>
    formatCardSearchText(
      extractJsxStringAttr(attrs, 'title'),
      extractJsxStringAttr(attrs, 'description'),
    ),
  );

  text = text.replace(FILE_SELF_CLOSING_PATTERN, (_full, attrs: string) => {
    const name = extractJsxStringAttr(attrs, 'name');
    return name ? name.trim() : '';
  });

  text = text.replace(ROLE_BADGE_SELF_CLOSING_PATTERN, (_full, attrs: string) => {
    const role = extractJsxStringAttr(attrs, 'role');
    return role ? role.trim() : '';
  });

  text = text.replace(GENERIC_JSX_SELF_CLOSING_PATTERN, (_full, attrs: string) =>
    formatCardSearchText(
      extractJsxStringAttr(attrs, 'title') ??
        extractJsxStringAttr(attrs, 'name') ??
        extractJsxStringAttr(attrs, 'label') ??
        extractJsxStringAttr(attrs, 'role'),
      extractJsxStringAttr(attrs, 'description'),
    ),
  );

  text = text.replace(GENERIC_JSX_OPEN_WITH_ATTRS_PATTERN, (_full, attrs: string) => {
    const title = extractJsxStringAttr(attrs, 'title');
    return title ? `${title.trim()} ` : '';
  });

  text = text.replace(GENERIC_JSX_CLOSE_PATTERN, '');

  return text;
}

/**
 * Strips raw MDX JSX markup and props (such as `<Card href="..." title="..." />`
 * and `<File name="..." />`) from searchable text while preserving human-readable
 * titles, descriptions, and inline code spans like `` `Auth<Viewer>` ``.
 */
export function sanitizeSearchText(raw: string): string {
  if (!raw.includes('<')) {
    return raw.replace(/\s+/g, ' ').trim();
  }

  const parts = raw.split(CODE_SPAN_PATTERN);
  const sanitized = parts
    .map((part, index) => (index % 2 === 1 ? part : sanitizeNonCodeSegment(part)))
    .join('');

  return sanitized.replace(/\s+/g, ' ').trim();
}

export function sanitizeStructuredData(data: StructuredData): StructuredData {
  return {
    headings: data.headings
      .map((heading) => ({
        ...heading,
        content: sanitizeSearchText(heading.content),
      }))
      .filter((heading) => heading.content.length > 0),
    contents: data.contents
      .map((item) => ({
        ...item,
        content: sanitizeSearchText(item.content),
      }))
      .filter((item) => item.content.length > 0),
  };
}

function fallbackTitleFromPath(filePath: string): string {
  const base = filePath.split('/').pop() ?? filePath;
  const dot = base.lastIndexOf('.');
  return dot > 0 ? base.slice(0, dot) : base;
}

export async function buildSanitizedSearchIndex(
  page: SearchablePage,
): Promise<AdvancedIndex> {
  let structuredData: StructuredData | undefined;
  if (page.data.structuredData) {
    structuredData =
      typeof page.data.structuredData === 'function'
        ? await page.data.structuredData()
        : page.data.structuredData;
  } else if (typeof page.data.load === 'function') {
    structuredData = (await page.data.load()).structuredData;
  }

  if (!structuredData) {
    throw new Error(
      `Cannot find structuredData for docs page "${page.url}" while building search index.`,
    );
  }

  return {
    id: page.url,
    url: page.url,
    title: sanitizeSearchText(page.data.title ?? fallbackTitleFromPath(page.path)),
    description: page.data.description
      ? sanitizeSearchText(page.data.description)
      : undefined,
    structuredData: sanitizeStructuredData(structuredData),
  };
}

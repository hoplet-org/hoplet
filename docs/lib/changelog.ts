import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export type Inline = { kind: 'text' | 'code' | 'strong' | 'link'; text: string; href?: string };
export type Block =
  | { kind: 'h3'; text: string }
  | { kind: 'h4'; text: string }
  | { kind: 'p'; parts: Inline[] }
  | { kind: 'ul'; items: Inline[][] };
export type Release = { version: string; id: string; note?: string; blocks: Block[] };

/** Splits a line of Keep-a-Changelog markdown into code, bold, link and text runs. */
export function inline(src: string): Inline[] {
  const out: Inline[] = [];
  const re = /`([^`]+)`|\*\*([^*]+)\*\*|\[([^\]]+)\]\(([^)]+)\)/g;
  let last = 0;
  for (const m of src.matchAll(re)) {
    if (m.index! > last) out.push({ kind: 'text', text: src.slice(last, m.index) });
    if (m[1]) out.push({ kind: 'code', text: m[1] });
    else if (m[2]) out.push({ kind: 'strong', text: m[2] });
    else out.push({ kind: 'link', text: m[3], href: m[4] });
    last = m.index! + m[0].length;
  }
  if (last < src.length) out.push({ kind: 'text', text: src.slice(last) });
  return out;
}

export function parseChangelog(md: string): Release[] {
  const releases: Release[] = [];
  let cur: Release | null = null;
  let list: Inline[][] | null = null;
  for (const raw of md.split('\n')) {
    const line = raw.trimEnd();
    const h2 = /^## \[?([^\]]+)\]?(.*)$/.exec(line);
    if (h2) {
      list = null;
      const version = h2[1].trim();
      cur = { version, id: version.toLowerCase().replace(/[^a-z0-9.]+/g, '-'), blocks: [] };
      releases.push(cur);
      continue;
    }
    if (!cur) continue;
    if (line.startsWith('#### ')) {
      list = null;
      cur.blocks.push({ kind: 'h4', text: line.slice(5) });
    } else if (line.startsWith('### ')) {
      list = null;
      cur.blocks.push({ kind: 'h3', text: line.slice(4) });
    } else if (line.startsWith('- ')) {
      if (!list) {
        list = [];
        cur.blocks.push({ kind: 'ul', items: list });
      }
      list.push(inline(line.slice(2)));
    } else if (line.trim() === '') {
      list = null;
    } else if (!cur.note && cur.blocks.length === 0) {
      cur.note = line;
    } else {
      list = null;
      cur.blocks.push({ kind: 'p', parts: inline(line) });
    }
  }
  return releases;
}

export function loadChangelog(): Release[] {
  return parseChangelog(readFileSync(join(process.cwd(), '..', 'CHANGELOG.md'), 'utf8'));
}

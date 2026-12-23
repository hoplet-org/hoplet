// Run from any directory after editing packages/ui/src/lib/catalog.json.
import { readFileSync, writeFileSync } from 'node:fs'

const catalog = JSON.parse(readFileSync(new URL('../../packages/ui/src/lib/catalog.json', import.meta.url)))
const page = new URL('../content/docs/platform/catalog.mdx', import.meta.url)
const intro = readFileSync(page, 'utf8').split("## What's in it")[0]
  .replace(/one of \d+ ready-made apps/, `one of ${catalog.length} ready-made apps`)
const lines = [intro.trimEnd(), '', "## What's in it"]
for (const category of new Set(catalog.map(t => t.category))) {
  lines.push('', `### ${category}`, '', '| App | What it does | Memory | Deployment | Links |', '| --- | --- | --- | --- | --- |')
  for (const t of catalog.filter(t => t.category === category)) {
    const links = []
    if (t.website !== t.repository) links.push(`[Website](${t.website})`)
    if (t.docs) links.push(`[Docs](${t.docs})`)
    links.push(`[Source](${t.repository})`)
    const mode = t.services ? `Compose · ${t.services.length} services` : t.volumes.length ? 'Persistent' : 'Stateless'
    lines.push(`| \`${t.id}\` | ${t.description} | ${t.memory_mb} MB | ${mode} | ${links.join(' · ')} |`)
  }
}
writeFileSync(page, lines.join('\n') + '\n')

import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import catalog from '../../../../packages/ui/src/lib/catalog.json';

export const dynamic = 'force-static';
export const dynamicParams = false;

export function generateStaticParams() {
  return catalog.map(({ id }) => ({ file: id + '.svg' }));
}

export async function GET(_request: Request, { params }: RouteContext<'/catalog-logos/[file]'>) {
  const { file } = await params;
  const app = catalog.find(({ id }) => file === id + '.svg');
  if (!app) return new Response(null, { status: 404 });

  const base = resolve(process.cwd(), '../packages/ui/src/assets/catalog', app.id);
  const logo = existsSync(base + '.dark.svg') ? base + '.dark.svg' : base + '.svg';
  return new Response(readFileSync(logo, 'utf8'), { headers: { 'Content-Type': 'image/svg+xml' } });
}

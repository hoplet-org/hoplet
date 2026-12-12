import type { MetadataRoute } from 'next';
import { site } from '@/lib/site';
import { source } from '@/lib/source';

export const dynamic = 'force-static';

export default function sitemap(): MetadataRoute.Sitemap {
  const pages = ['/', '/download/', '/changelog/'].map((p, i) => ({
    url: `${site.url}${p}`,
    changeFrequency: 'weekly' as const,
    priority: i === 0 ? 1 : 0.7,
  }));
  const docs = source.getPages().map((page) => ({
    url: `${site.url}${page.url.endsWith('/') ? page.url : `${page.url}/`}`,
    changeFrequency: 'weekly' as const,
    priority: 0.6,
  }));
  return [...pages, ...docs];
}

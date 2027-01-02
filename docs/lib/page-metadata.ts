import type { Metadata } from 'next';
import { site } from './site';

export function pageMetadata(title: string, description: string | undefined, path: string, article = false): Metadata {
  const canonical = path.endsWith('/') ? path : path + '/';
  const images = [{ url: '/opengraph-image', width: 1200, height: 630, alt: site.title }];
  const preview = { title: title + ' · ' + site.name, description: description || site.description, images };
  return {
    title,
    description: preview.description,
    alternates: { canonical },
    openGraph: { ...preview, siteName: site.name, url: canonical, type: article ? 'article' : 'website' },
    twitter: { ...preview, card: 'summary_large_image' },
  };
}

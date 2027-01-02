import { pageMetadata } from '@/lib/page-metadata';
import type { Metadata } from 'next';
import { DownloadPageClient } from '@/components/site/download/download-page-client';
import { site } from '@/lib/site';

export const metadata: Metadata = pageMetadata(
  'Download Hoplet for Linux, macOS and Windows',
  'Install Hoplet on a Linux server and download the desktop app or CLI for macOS, Windows and Linux.',
  '/download/',
);

const jsonLd = {
  '@context': 'https://schema.org',
  '@type': 'SoftwareApplication',
  name: site.name,
  description: metadata.description,
  url: `${site.url}/download/`,
  applicationCategory: 'DeveloperApplication',
  operatingSystem: 'Linux, macOS, Windows',
  downloadUrl: `${site.url}/download/`,
  codeRepository: site.repository,
  offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
};

export default function DownloadPage() {
  return (
    <>
      <script
        type="application/ld+json"
        // eslint-disable-next-line react/no-danger
        dangerouslySetInnerHTML={{ __html: JSON.stringify(jsonLd).replace(/</g, '\\u003c') }}
      />
      <DownloadPageClient />
    </>
  );
}

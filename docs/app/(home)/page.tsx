import type { Metadata } from 'next';
import { site } from '@/lib/site';
import { Hero } from '@/components/site/home/hero';
import { Servers } from '@/components/site/home/servers';
import { Sources } from '@/components/site/home/sources';
import { Agents } from '@/components/site/home/agents';
import { Light } from '@/components/site/home/light';
import { Handled } from '@/components/site/home/handled';
import { WaysIn } from '@/components/site/home/ways-in';
import { Yours } from '@/components/site/home/yours';
import { Closing } from '@/components/site/home/closing';

export const metadata: Metadata = {
  title: { absolute: site.title },
  alternates: { canonical: '/' },
};

const jsonLd = {
  '@context': 'https://schema.org',
  '@type': 'SoftwareApplication',
  name: site.name,
  description: site.description,
  url: site.url,
  applicationCategory: 'DeveloperApplication',
  operatingSystem: 'Linux',
  softwareVersion: site.version,
  license: `https://spdx.org/licenses/${site.license}.html`,
  codeRepository: site.repository,
  offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
};

export default function HomePage() {
  return (
    <>
      <script
        type="application/ld+json"
        // eslint-disable-next-line react/no-danger
        dangerouslySetInnerHTML={{ __html: JSON.stringify(jsonLd).replace(/</g, '\\u003c') }}
      />
      <Hero />
      <Sources />
      <Agents />
      <Handled />
      <Light />
      <WaysIn />
      <Servers />
      <Yours />
      <Closing />
    </>
  );
}

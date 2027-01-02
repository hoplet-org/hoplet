import type { Metadata } from 'next';
import { site } from '@/lib/site';
import { Hero } from '@/components/site/home/hero';
import { Sources } from '@/components/site/home/sources';
import { Features } from '@/components/site/home/features';
import { Agents } from '@/components/site/home/agents';
import { Migration, Machines, Recovery } from '@/components/site/home/infrastructure';
import { Memory } from '@/components/site/home/memory';
import { Included } from '@/components/site/home/included';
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
      <Features />
      <Migration />
      <Agents />
      <Memory />
      <Machines />
      <Included />
      <WaysIn />
      <Recovery />
      <Yours />
      <Closing />
    </>
  );
}

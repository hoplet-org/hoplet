import { AnalyticsSettings } from '@/components/site/analytics';
import { pageMetadata } from '@/lib/page-metadata';
import type { Metadata } from 'next';
import { notFound } from 'next/navigation';
import {
  DocsBody,
  DocsDescription,
  DocsPage,
  DocsTitle,
} from 'fumadocs-ui/page';
import { getMDXComponents } from '@/mdx-components';
import { PageActions } from '@/components/page-actions';
import { markdownUrl, source } from '@/lib/source';
import { site } from '@/lib/site';

// Rebuilt from Rust source, so edits on GitHub would be lost.
const GENERATED = new Set(['api/endpoints.mdx', 'mcp/tools-reference.mdx']);

type PageProps = { params: Promise<{ slug?: string[] }> };

export default async function Page({ params }: PageProps) {
  const { slug } = await params;
  const page = source.getPage(slug);
  if (!page) notFound();
  const Content = page.data.body;

  return (
    <DocsPage toc={page.data.toc} tableOfContent={{ style: 'clerk' }}>
      <DocsTitle>{page.data.title}</DocsTitle>
      <DocsDescription>{page.data.description}</DocsDescription>
      <PageActions
        markdownUrl={markdownUrl(page.url)}
        editUrl={GENERATED.has(page.path) ? undefined : `${site.repository}/edit/main/docs/content/docs/${page.path}`}
      />
      <DocsBody>
        <Content components={getMDXComponents()} />
      </DocsBody>
      <AnalyticsSettings className="self-start text-sm text-fd-muted-foreground hover:underline" />
    </DocsPage>
  );
}

export function generateStaticParams() {
  return source.generateParams();
}

export async function generateMetadata({
  params,
}: PageProps): Promise<Metadata> {
  const page = source.getPage((await params).slug);
  if (!page) notFound();
  const metadata = pageMetadata(page.data.title, page.data.description, page.url, true);
  return {
    ...metadata,
    alternates: { ...metadata.alternates, types: { 'text/markdown': markdownUrl(page.url) } },
  };
}

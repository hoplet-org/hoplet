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
  return {
    title: page.data.title,
    description: page.data.description,
    alternates: {
      canonical: page.url.endsWith('/') ? page.url : `${page.url}/`,
      types: { 'text/markdown': markdownUrl(page.url) },
    },
    openGraph: { title: page.data.title, description: page.data.description, url: page.url, type: 'article' },
  };
}

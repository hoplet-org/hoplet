import type { ReactNode } from 'react';
import { DocsLayout } from 'fumadocs-ui/layouts/docs';
import { source } from '@/lib/source';
import { HopletWordmark } from '@/components/hoplet-logo';
import { AnimatedThemeToggler } from '@/components/theme-toggler';
import { site } from '@/lib/site';

export default function Layout({ children }: { children: ReactNode }) {
  return (
    <DocsLayout
      tree={source.getPageTree()}
      nav={{
        title: (
          <span className="flex items-center gap-2">
            <HopletWordmark className="text-[20px] text-foreground" />
            <span className="text-[13px] font-medium text-muted-foreground">Docs</span>
            <span className="rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[11px] font-medium text-muted-foreground tabular-nums">
              v{site.version}
            </span>
          </span>
        ),
        url: '/',
      }}
      githubUrl={site.repository}
      sidebar={{ defaultOpenLevel: 0 }}
      slots={{ themeSwitch: AnimatedThemeToggler }}
    >
      {children}
    </DocsLayout>
  );
}

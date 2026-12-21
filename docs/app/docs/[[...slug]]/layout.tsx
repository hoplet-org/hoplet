import type { ReactNode } from 'react';
import { DocsLayout } from 'fumadocs-ui/layouts/docs';
import { source } from '@/lib/source';
import { RigLogo } from '@/components/rig-logo';
import { AnimatedThemeToggler } from '@/components/theme-toggler';
import { site } from '@/lib/site';

export default function Layout({ children }: { children: ReactNode }) {
  return (
    <DocsLayout
      tree={source.getPageTree()}
      nav={{
        title: (
          <span className="flex items-center gap-2">
            <RigLogo className="size-[18px] shrink-0 text-foreground" />
            <span className="font-display text-[19px] leading-none font-semibold tracking-[-0.01em] text-foreground">
              rig
            </span>
            <span className="text-[13px] font-medium text-muted-foreground">Docs</span>
            <span className="rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[11px] font-medium text-muted-foreground tabular-nums">
              v{site.version}
            </span>
          </span>
        ),
        url: '/',
      }}
      links={[
        { text: 'Get Rig', url: '/download/' },
        { text: 'Changelog', url: '/changelog/' },
      ]}
      githubUrl={site.repository}
      sidebar={{ defaultOpenLevel: 1 }}
      slots={{ themeSwitch: AnimatedThemeToggler }}
    >
      {children}
    </DocsLayout>
  );
}

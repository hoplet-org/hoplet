import '@/components/site/home/landing.css';
import type { ReactNode } from 'react';
import { MotionProvider } from '@/components/site/motion-provider';
import { SiteHeader } from '@/components/site/site-header';
import { SiteFooter } from '@/components/site/site-footer';

export default function HomeLayout({ children }: { children: ReactNode }) {
  return (
    <MotionProvider>
    <div className="site flex min-h-screen flex-col bg-black text-paper">
      <a
        href="#main"
        className="sr-only z-[60] rounded-md bg-paper px-4 py-2 text-ink-900 focus:not-sr-only focus:fixed focus:top-3 focus:left-3"
      >
        Skip to content
      </a>
      <SiteHeader />
      <main id="main" className="flex-1">
        {children}
      </main>
      <SiteFooter />
    </div>
    </MotionProvider>
  );
}

'use client';

import Link from 'next/link';
import { useEffect, useState } from 'react';
import { Menu, X } from 'lucide-react';
import { RigWordmark } from '@/components/rig-logo';
import { GitHubIcon } from '@/components/site/icons';
import { site } from '@/lib/site';
import { cn } from '@/lib/cn';

const links = [
  { href: '/docs/', label: 'Docs' },
  { href: '/download/', label: 'Download' },
  { href: '/changelog/', label: 'Changelog' },
];

export function SiteHeader() {
  const [scrolled, setScrolled] = useState(false);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    const onScroll = () => setScrolled(window.scrollY > 8);
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false);
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open]);

  return (
    <header
      className={cn(
        'sticky top-0 z-50 border-b transition-[background-color,border-color] duration-200',
        scrolled || open
          ? 'border-basalt-700/80 bg-basalt-900/85 backdrop-blur-md'
          : 'border-transparent bg-transparent',
      )}
    >
      <nav aria-label="Main" className="mx-auto flex h-16 max-w-[1200px] items-center justify-between px-5 sm:px-8">
        <Link href="/" aria-label="Rig home" className="rounded-sm text-porcelain focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft">
          <RigWordmark className="text-[17px]" />
        </Link>

        <div className="hidden items-center gap-1 md:flex">
          {links.map((l) => (
            <Link
              key={l.href}
              href={l.href}
              className="rounded-md px-3 py-2 text-[14px] text-mist-300 transition-colors duration-150 hover:text-porcelain focus-visible:outline-2 focus-visible:outline-mulberry-soft"
            >
              {l.label}
            </Link>
          ))}
          <a
            href={site.repository}
            className="ml-2 inline-flex items-center gap-2 rounded-md border border-basalt-600 px-3 py-1.5 text-[14px] text-porcelain transition-colors duration-150 hover:border-mist-400/60 hover:bg-basalt-800 focus-visible:outline-2 focus-visible:outline-mulberry-soft"
          >
            <GitHubIcon className="size-4" />
            GitHub
          </a>
        </div>

        <button
          type="button"
          className="-mr-2 rounded-md p-2 text-mist-300 hover:text-porcelain focus-visible:outline-2 focus-visible:outline-mulberry-soft md:hidden"
          aria-expanded={open}
          aria-controls="mobile-nav"
          aria-label={open ? 'Close menu' : 'Open menu'}
          onClick={() => setOpen((v) => !v)}
        >
          {open ? <X className="size-5" aria-hidden /> : <Menu className="size-5" aria-hidden />}
        </button>
      </nav>

      {open && (
        <div id="mobile-nav" className="border-t border-basalt-700 px-5 pb-5 md:hidden">
          <ul className="flex flex-col pt-2">
            {[...links, { href: site.repository, label: 'GitHub' }].map((l) => (
              <li key={l.href}>
                <a
                  href={l.href}
                  onClick={() => setOpen(false)}
                  className="block border-b border-basalt-800 py-3.5 text-[16px] text-porcelain"
                >
                  {l.label}
                </a>
              </li>
            ))}
          </ul>
        </div>
      )}
    </header>
  );
}

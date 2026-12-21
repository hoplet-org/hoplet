'use client';

import Link from 'next/link';
import { usePathname } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import { Menu, X } from 'lucide-react';
import { RigWordmark } from '@/components/rig-logo';
import { GitHubIcon } from '@/components/site/icons';
import { site } from '@/lib/site';
import { cn } from '@/lib/cn';

const links = [
  { href: '/docs/', label: 'Docs' },
  { href: '/download/', label: 'Get Rig' },
  { href: '/changelog/', label: 'Changelog' },
];

function isActiveRoute(pathname: string | null, href: string) {
  if (!pathname) return false;
  const current = pathname.endsWith('/') ? pathname : `${pathname}/`;
  const target = href.endsWith('/') ? href : `${href}/`;
  if (target === '/docs/') return current.startsWith('/docs/');
  return current === target;
}

export function SiteHeader() {
  const pathname = usePathname();
  const [scrolled, setScrolled] = useState(false);
  const [open, setOpen] = useState(false);
  const menuButtonRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const onScroll = () => setScrolled(window.scrollY > 8);
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  useEffect(() => {
    setOpen(false);
  }, [pathname]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setOpen(false);
        menuButtonRef.current?.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open]);

  return (
    <header
      className={cn(
        'sticky top-0 z-50 border-b transition-[background-color,border-color] duration-200',
        scrolled || open
          ? 'border-basalt-700/80 bg-black/85 backdrop-blur-md'
          : 'border-white/10 bg-black',
      )}
    >
      <nav aria-label="Main" className="mx-auto flex h-19 max-w-[1200px] items-center justify-between px-5 sm:px-8">
        <Link
          href="/"
          aria-label="Rig home"
          className="rounded-sm text-porcelain focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft"
        >
          <RigWordmark className="text-[22px]" />
        </Link>

        <div className="hidden items-center gap-3 md:flex">
          {links.map((l) => {
            const active = isActiveRoute(pathname, l.href);
            return (
              <Link
                key={l.href}
                href={l.href}
                aria-current={active ? 'page' : undefined}
                className={cn(
                  'rounded-md px-3 py-2 text-[14px] transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft',
                  active
                    ? 'font-medium text-porcelain underline decoration-mulberry-soft decoration-2 underline-offset-[6px]'
                    : 'text-mist-300 hover:text-porcelain',
                )}
              >
                {l.label}
              </Link>
            );
          })}
          <a
            href={site.repository}
            className="ml-2 inline-flex items-center gap-2 rounded-md px-3 py-2 text-[14px] text-mist-300 transition-colors duration-150 hover:text-porcelain focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft"
          >
            <GitHubIcon className="size-4" />
            <span>GitHub</span>
          </a>
        </div>

        <button
          ref={menuButtonRef}
          type="button"
          className="-mr-2 inline-flex size-11 items-center justify-center rounded-md text-mist-300 transition-colors duration-150 hover:text-porcelain focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft md:hidden"
          aria-expanded={open}
          aria-controls="mobile-nav"
          aria-label={open ? 'Close menu' : 'Open menu'}
          onClick={() => setOpen((v) => !v)}
        >
          {open ? <X className="size-5" aria-hidden="true" /> : <Menu className="size-5" aria-hidden="true" />}
        </button>
      </nav>

      {open && (
        <div id="mobile-nav" className="border-t border-basalt-700 px-5 pb-5 md:hidden">
          <ul className="flex flex-col pt-2">
            {links.map((l) => {
              const active = isActiveRoute(pathname, l.href);
              return (
                <li key={l.href}>
                  <Link
                    href={l.href}
                    aria-current={active ? 'page' : undefined}
                    onClick={() => setOpen(false)}
                    className={cn(
                      'flex min-h-11 items-center border-b border-basalt-800 py-3 text-[16px] transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft',
                      active
                        ? 'font-medium text-porcelain underline decoration-mulberry-soft decoration-2 underline-offset-4'
                        : 'text-mist-300 hover:text-porcelain',
                    )}
                  >
                    {l.label}
                  </Link>
                </li>
              );
            })}
            <li>
              <a
                href={site.repository}
                onClick={() => setOpen(false)}
                className="flex min-h-11 items-center gap-2 border-b border-basalt-800 py-3 text-[16px] text-mist-300 transition-colors duration-150 hover:text-porcelain focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft"
              >
                <GitHubIcon className="size-4" />
                <span>GitHub</span>
              </a>
            </li>
          </ul>
        </div>
      )}
    </header>
  );
}

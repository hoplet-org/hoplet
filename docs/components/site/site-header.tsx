'use client';
// Shrinking bar adapted from Aceternity UI: https://ui.aceternity.com/components/resizable-navbar

import Link from 'next/link';
import { usePathname } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import { Menu, X } from 'lucide-react';
import { HopletWordmark } from '@/components/hoplet-logo';
import { GitHubIcon } from '@/components/site/icons';
import { site } from '@/lib/site';
import { cn } from '@/lib/cn';

const links = [
  { href: '/#features', label: 'Features' },
  { href: '/docs/', label: 'Docs' },
  { href: '/changelog/', label: 'Changelog' },
];
const cta = { href: '/download/', label: 'Get Hoplet' };

function isActiveRoute(pathname: string | null, href: string) {
  if (!pathname || href.includes('#')) return false;
  const current = pathname.endsWith('/') ? pathname : `${pathname}/`;
  if (href === '/docs/') return current.startsWith(href);
  return current === href;
}

const spring = { type: 'spring', stiffness: 200, damping: 34 } as const;

export function SiteHeader() {
  const pathname = usePathname();
  const [scrolled, setScrolled] = useState(false);
  const [open, setOpen] = useState(false);
  const [hovered, setHovered] = useState<string | null>(null);
  const menuButtonRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const onScroll = () => setScrolled(window.scrollY > 60);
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
    <header className="sticky top-0 z-50 h-19 px-3 sm:px-5">
      <motion.div
        initial={false}
        animate={{ maxWidth: scrolled ? 780 : 1200, y: scrolled ? 10 : 6 }}
        transition={spring}
        className={cn(
          'mx-auto rounded-[28px] border transition-[background-color,border-color,box-shadow] duration-300',
          scrolled || open
            ? 'border-ink-700 bg-ink-950/85 shadow-[0_16px_48px_-12px_#000,inset_0_1px_0_#ffffff14] backdrop-blur-lg'
            : 'border-transparent',
        )}
      >
        <nav aria-label="Main" className="relative flex h-14 items-center justify-between pr-2 pl-4 sm:pl-5">
          <Link href="/" aria-label="Hoplet home" className="relative z-10 rounded-sm text-paper">
            <HopletWordmark className="text-[25px]" />
          </Link>

          <div className="absolute inset-0 hidden items-center justify-center md:flex" onMouseLeave={() => setHovered(null)}>
            {links.map((l) => {
              const active = isActiveRoute(pathname, l.href);
              return (
                <Link
                  key={l.href}
                  href={l.href}
                  aria-current={active ? 'page' : undefined}
                  onMouseEnter={() => setHovered(l.href)}
                  className={cn(
                    'relative rounded-full px-4 py-2 text-[14.5px] font-medium transition-colors duration-150',
                    active || hovered === l.href ? 'text-paper' : 'text-ash-300',
                  )}
                >
                  {(hovered ? hovered === l.href : active) && (
                    <motion.span layoutId="nav-pill" transition={spring} className="absolute inset-0 rounded-full bg-ink-800" />
                  )}
                  <span className="relative">{l.label}</span>
                </Link>
              );
            })}
          </div>

          <div className="relative z-10 flex items-center gap-1">
            <a
              href={site.repository}
              aria-label="Hoplet on GitHub"
              className="hidden size-10 place-items-center rounded-full text-ash-300 transition-colors duration-150 hover:bg-ink-800 hover:text-paper md:grid"
            >
              <GitHubIcon className="size-[18px]" />
            </a>
            <Link
              href={cta.href}
              aria-current={isActiveRoute(pathname, cta.href) ? 'page' : undefined}
              className="hidden h-10 items-center rounded-full bg-paper px-4.5 text-[14.5px] font-semibold text-ink-950 transition-colors duration-150 hover:bg-[#d9d9d9] md:inline-flex"
            >
              {cta.label}
            </Link>
            <button
              ref={menuButtonRef}
              type="button"
              className="inline-flex size-11 items-center justify-center rounded-full text-ash-300 hover:text-paper md:hidden"
              aria-expanded={open}
              aria-controls="mobile-nav"
              aria-label={open ? 'Close menu' : 'Open menu'}
              onClick={() => setOpen((v) => !v)}
            >
              {open ? <X className="size-5" aria-hidden="true" /> : <Menu className="size-5" aria-hidden="true" />}
            </button>
          </div>
        </nav>

        <AnimatePresence initial={false}>
          {open && (
            <motion.div
              id="mobile-nav"
              initial={{ height: 0, opacity: 0 }}
              animate={{ height: 'auto', opacity: 1 }}
              exit={{ height: 0, opacity: 0 }}
              transition={{ duration: 0.22, ease: [0.25, 1, 0.5, 1] }}
              className="overflow-hidden md:hidden"
            >
              <ul className="flex flex-col px-3 pb-4">
                {[...links, { href: site.repository, label: 'GitHub' }].map((l) => {
                  const active = isActiveRoute(pathname, l.href);
                  return (
                    <li key={l.href}>
                      <Link
                        href={l.href}
                        aria-current={active ? 'page' : undefined}
                        onClick={() => setOpen(false)}
                        className={cn(
                          'flex min-h-12 items-center rounded-xl px-3 text-[17px] font-medium outline-offset-[-2px]! hover:text-paper',
                          active ? 'bg-ink-800 text-paper' : 'text-ash-300',
                        )}
                      >
                        {l.label}
                      </Link>
                    </li>
                  );
                })}
                <li className="mt-3">
                  <Link
                    href={cta.href}
                    aria-current={isActiveRoute(pathname, cta.href) ? 'page' : undefined}
                    onClick={() => setOpen(false)}
                    className="flex min-h-12 items-center justify-center rounded-2xl bg-paper text-[16px] font-semibold text-ink-950"
                  >
                    {cta.label}
                  </Link>
                </li>
              </ul>
            </motion.div>
          )}
        </AnimatePresence>
      </motion.div>
    </header>
  );
}

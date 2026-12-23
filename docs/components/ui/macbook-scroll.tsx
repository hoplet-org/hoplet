'use client';
// Adapted from Aceternity UI: https://ui.aceternity.com/components/macbook-scroll

import { useEffect, useRef, useState, type ReactNode } from 'react';
import { motion, useScroll, useTransform } from 'motion/react';
import {
  ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Command, FastForward, Globe, LayoutGrid, Mic, Moon, Play,
  Rewind, Search, Sun, SunDim, Volume, Volume1, Volume2,
} from 'lucide-react';
import { HopletMark } from '@/components/hoplet-mark';
import { cn } from '@/lib/cn';

/** How far the open screen rides along with the scroll, and how large it gets. */
const PHONE = { scale: 1, travel: 380 };
const TABLET = { scale: 1.3, travel: 560 };
const DESKTOP = { scale: 1.5, travel: 640 };

/** The screen is laid out at its largest size and scaled down, so the screenshot stays sharp. */
const DRAWN = 1.5;

export function MacbookScroll({ src, alt, title }: { src: string; alt: string; title: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [fit, setFit] = useState(DESKTOP);
  const { scrollYProgress } = useScroll({ target: ref, offset: ['start start', 'end start'] });

  useEffect(() => {
    const update = () => setFit(innerWidth < 768 ? PHONE : innerWidth < 1100 ? TABLET : DESKTOP);
    update();
    addEventListener('resize', update);
    return () => removeEventListener('resize', update);
  }, []);

  const scaleX = useTransform(scrollYProgress, [0, 0.3], [1.2 / DRAWN, fit.scale / DRAWN]);
  const scaleY = useTransform(scrollYProgress, [0, 0.3], [0.6 / DRAWN, fit.scale / DRAWN]);
  const y = useTransform(scrollYProgress, [0, 0.6], [0, fit.travel]);
  const rotateX = useTransform(scrollYProgress, [0.04, 0.06, 0.3], [-28, -28, 0]);
  const titleY = useTransform(scrollYProgress, [0, 0.3], [0, 100]);
  const titleOpacity = useTransform(scrollYProgress, [0.05, 0.26], [1, 0]);

  return (
    <div ref={ref} className="relative overflow-x-clip">
      <motion.div style={{ y: titleY, opacity: titleOpacity }} className="motion-reduce:transform-none! motion-reduce:opacity-100!">
        {title}
      </motion.div>

      <img
        src={src}
        alt={alt}
        width="2400"
        height="1800"
        loading="lazy"
        className="mx-auto mb-16 hidden h-auto w-[min(960px,100%-40px)] rounded-xl border border-ink-700 motion-reduce:block"
      />

      <div className="flex flex-col items-center pb-[270px] [perspective:800px] [zoom:.6] motion-reduce:hidden min-[380px]:[zoom:.7] sm:[zoom:1] md:pb-[620px] min-[1100px]:pb-[800px]">
        <div className="relative z-10 [perspective:1200px]">
          <div
            className="relative h-48 w-[32rem] origin-bottom rounded-2xl bg-[#010101] p-2"
            style={{ transform: 'perspective(800px) rotateX(-25deg) translateZ(0)' }}
          >
            <div className="absolute inset-0 grid place-items-center rounded-lg bg-[#010101] shadow-[inset_0_2px_0_2px_#171717]">
              <HopletMark className="w-14 text-white" />
            </div>
          </div>
          <motion.div
            style={{ scaleX, scaleY, rotateX, y, transformOrigin: 'top' }}
            className="absolute top-0 -left-32 h-[36rem] w-[48rem] rounded-3xl bg-[#010101] p-3 shadow-[0_0_0_1.5px_#2a2a2a]"
          >
            <img src={src} alt={alt} width="2400" height="1800" className="size-full rounded-xl object-cover object-left-top" />
          </motion.div>
        </div>

        <div aria-hidden="true" className="relative h-[22rem] w-[32rem] overflow-hidden rounded-2xl bg-[#272729]">
          <div className="h-10">
            <div className="mx-auto h-4 w-4/5 bg-[#050505]" />
          </div>
          <div className="flex">
            <Speaker />
            <Keypad />
            <Speaker />
          </div>
          <div className="mx-auto my-1 h-32 w-2/5 rounded-xl shadow-[inset_0_0_1px_1px_#00000040]" />
          <div className="absolute inset-x-0 bottom-0 mx-auto h-2 w-20 rounded-t-3xl bg-linear-to-t from-[#272729] to-[#050505]" />
        </div>
      </div>
    </div>
  );
}

function Speaker() {
  return (
    <div className="w-[10%] px-[0.5px]">
      <div className="mt-2 h-40 bg-[radial-gradient(circle,#08080a_0.5px,transparent_0.5px)] bg-size-[3px_3px]" />
    </div>
  );
}

type KeyDef = { top?: ReactNode; label?: ReactNode; wide?: string; align?: string };
const icon = 'size-[6px]';
const key = (label: ReactNode, top?: ReactNode): KeyDef => ({ label, top });
const letters = (row: string) => [...row].map((l) => key(l));
const pairs = (row: string) => row.split(' ').map((p) => key(p[1], p[0]));
const left = (label: string, wide: string): KeyDef => ({ label, wide, align: 'items-start justify-end pl-1 pb-0.5' });
const right = (label: string, wide: string): KeyDef => ({ label, wide, align: 'items-end justify-end pr-1 pb-0.5' });
const functionIcons = [SunDim, Sun, LayoutGrid, Search, Mic, Moon, Rewind, Play, FastForward, Volume, Volume1, Volume2];

const rows: KeyDef[][] = [
  [left('esc', 'w-10'), ...functionIcons.map((Icon, i) => key(`F${i + 1}`, <Icon className={icon} />)), key(<i className="block size-3.5 rounded-full border border-neutral-800 bg-black" />)],
  [...pairs('~` !1 @2 #3 $4 %5 ^6 &7 *8 (9 )0 _- +='), right('delete', 'w-10')],
  [left('tab', 'w-10'), ...letters('QWERTYUIOP'), ...pairs('{[ }] |\\')],
  [left('caps lock', 'w-[2.8rem]'), ...letters('ASDFGHJKL'), ...pairs(':; "\''), right('return', 'w-[2.85rem]')],
  [left('shift', 'w-[3.65rem]'), ...letters('ZXCVBNM'), ...pairs('<, >. ?/'), right('shift', 'w-[3.65rem]')],
];

function Keypad() {
  return (
    <div className="mx-1 w-4/5 rounded-md bg-[#050505] p-1">
      {rows.map((row, i) => (
        <div key={i} className="mb-[2px] flex gap-[2px]">
          {row.map((k, j) => <Key key={j} {...k} />)}
        </div>
      ))}
      <div className="flex gap-[2px]">
        <Key top="fn" label={<Globe className={icon} />} />
        <Key top="⌃" label="control" />
        <Key top="⌥" label="option" />
        <Key top={<Command className={icon} />} label="command" wide="w-8" />
        <Key wide="w-[8.2rem]" />
        <Key top={<Command className={icon} />} label="command" wide="w-8" />
        <Key top="⌥" label="option" />
        <div className="flex h-6 w-[4.9rem] items-end gap-[2px]">
          <Key half label={<ChevronLeft className={icon} />} />
          <div className="flex flex-col">
            <Key half label={<ChevronUp className={icon} />} />
            <Key half label={<ChevronDown className={icon} />} />
          </div>
          <Key half label={<ChevronRight className={icon} />} />
        </div>
      </div>
    </div>
  );
}

function Key({ top, label, wide = 'w-6', align = 'items-center justify-center', half }: KeyDef & { half?: boolean }) {
  return (
    <div className="shrink-0 rounded-[4px] bg-white/20 p-[0.5px] shadow-[0_0_5px_#ffffff55]">
      <div className={cn('flex flex-col gap-0.5 rounded-[3.5px] bg-[#0a090d] text-[5px] leading-none text-white', half ? 'h-3' : 'h-6', wide, align)}>
        {top && <span>{top}</span>}
        {label && <span>{label}</span>}
      </div>
    </div>
  );
}

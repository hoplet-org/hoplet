'use client';
// Adapted from Aceternity UI: https://ui.aceternity.com/components/container-cover
// One spring ("warp", 0 to 1) drives every part, so leaving slows it down instead of cutting it off.

import { useRef, useState, type ReactNode } from 'react';
import { motion, useAnimationFrame, useInView, useMotionValue, useReducedMotion, useSpring, useTransform } from 'motion/react';
import { cn } from '@/lib/cn';

const mix = (from: number, to: number, t: number) => from + (to - from) * t;
/** Uneven but repeatable numbers from 0 to 1, so nothing falls into step. */
const scatter = (i: number, seed = 1) => {
  const n = Math.sin(i * 12.9898 + seed * 78.233) * 43758.5453;
  return n - Math.floor(n);
};

type Field = { width: number; height: number; beams: { x: number; y: number }[]; stars: { x: number; y: number }[] };

function fieldFor(width: number, height: number): Field {
  const beams = Math.floor(height / 11);
  return {
    width,
    height,
    beams: Array.from({ length: beams }, (_, i) => ({ x: scatter(i + 1) * width * 3 - width * 2, y: ((i + 1) * height) / (beams + 1) })),
    stars: Array.from({ length: Math.round((width * height) / 380) }, (_, i) => ({ x: scatter(i, 2) * width, y: scatter(i, 3) * height })),
  };
}

export function Cover({ children, className }: { children: ReactNode; className?: string }) {
  const root = useRef<HTMLSpanElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const field = useRef<Field | null>(null);
  const [hovered, setHovered] = useState(false);
  const visible = useInView(root);
  const still = useReducedMotion();

  const warp = useSpring(0, { stiffness: 70, damping: 17 });
  const scale = useTransform(warp, [0, 1], [1, 0.95]);
  const skewX = useTransform(warp, [0, 1], [0, -7]);
  const x = useMotionValue(0);
  const y = useMotionValue(0);

  function hover(on: boolean) {
    setHovered(on);
    if (!still) warp.set(on ? 1 : 0);
  }

  useAnimationFrame((time, delta) => {
    const el = canvas.current;
    const ctx = el?.getContext('2d');
    if (!el || !ctx || still || !visible) return;
    const { clientWidth: width, clientHeight: height } = el;
    if (field.current?.width !== width || field.current.height !== height) {
      const ratio = Math.min(window.devicePixelRatio, 2);
      el.width = width * ratio;
      el.height = height * ratio;
      ctx.scale(ratio, ratio);
      field.current = fieldFor(width, height);
    }

    const w = Math.min(1, Math.max(0, warp.get()));
    const dt = Math.min(delta, 50) / 1000;
    x.set(Math.sin(time / 21) * 1.6 * w);
    y.set(Math.sin(time / 17) * 1.4 * w);

    ctx.clearRect(0, 0, width, height);
    field.current.beams.forEach((beam, i) => {
      const pace = 0.7 + scatter(i + 1) * 0.6;
      const length = width * mix(0.14, 0.5, w);
      beam.x += width * pace * mix(0.45, 2.6, w) * dt;
      if (beam.x - length > width) beam.x = -width * mix(1.2, 0.1, w) * pace;
      const streak = ctx.createLinearGradient(beam.x - length, 0, beam.x, 0);
      streak.addColorStop(0, '#fff0');
      streak.addColorStop(0.85, '#fff');
      streak.addColorStop(1, '#fff0');
      ctx.globalAlpha = mix(0.8, 0.6, w);
      ctx.fillStyle = streak;
      ctx.fillRect(beam.x - length, beam.y, length, 1);
    });
    ctx.fillStyle = '#fff';
    field.current.stars.forEach((star, i) => {
      const pace = 0.4 + scatter(i + 1);
      star.x = (star.x + width * pace * w * dt) % width;
      ctx.globalAlpha = w * pace * 0.6;
      ctx.fillRect(star.x, star.y, 1 + 12 * pace * w, 1);
    });
  });

  return (
    <span
      ref={root}
      onMouseEnter={() => hover(true)}
      onMouseLeave={() => hover(false)}
      className={cn(
        'relative inline-block rounded-md px-[0.16em] py-[0.06em] whitespace-nowrap transition-colors duration-500',
        hovered ? 'bg-ink-900' : 'bg-ink-850',
      )}
    >
      <canvas ref={canvas} aria-hidden="true" className="absolute inset-0 size-full rounded-[inherit]" />
      <motion.span style={{ scale, skewX, x, y }} className={cn('relative inline-block', className)}>
        {children}
      </motion.span>
      {['-top-[3px] -left-[3px]', '-top-[3px] -right-[3px]', '-bottom-[3px] -left-[3px]', '-right-[3px] -bottom-[3px]'].map((corner) => (
        <span key={corner} aria-hidden="true" className={cn('absolute size-1.5 rounded-full bg-ash-400', corner)} />
      ))}
    </span>
  );
}

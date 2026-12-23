'use client';
// Adapted from Motion Primitives: https://motion-primitives.com/docs/infinite-slider

import { useEffect, useRef, type ReactNode } from 'react';
import { animate, motion, useMotionValue, useReducedMotion, type AnimationPlaybackControls } from 'motion/react';
import { cn } from '@/lib/cn';

export function InfiniteSlider({
  children,
  gap = 16,
  speed = 40,
  reverse = false,
  className,
}: {
  children: ReactNode;
  gap?: number;
  /** Pixels per second. */
  speed?: number;
  reverse?: boolean;
  className?: string;
}) {
  const group = useRef<HTMLDivElement>(null);
  const controls = useRef<AnimationPlaybackControls | null>(null);
  const x = useMotionValue(0);
  const still = useReducedMotion();

  useEffect(() => {
    const el = group.current;
    if (!el || still) return;
    const observer = new ResizeObserver(() => {
      controls.current?.stop();
      const distance = el.offsetWidth + gap;
      controls.current = animate(x, reverse ? [-distance, 0] : [0, -distance], {
        ease: 'linear',
        duration: distance / speed,
        repeat: Infinity,
      });
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
      controls.current?.stop();
    };
  }, [gap, reverse, speed, still, x]);

  return (
    <div
      className={cn('overflow-hidden', className)}
      onMouseEnter={() => controls.current?.pause()}
      onMouseLeave={() => controls.current?.play()}
    >
      <motion.div className="flex w-max" style={{ x, gap }}>
        <div ref={group} className="flex shrink-0" style={{ gap }}>{children}</div>
        <div aria-hidden="true" className="flex shrink-0" style={{ gap }}>{children}</div>
      </motion.div>
    </div>
  );
}

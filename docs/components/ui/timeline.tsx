'use client';
// Adapted from Aceternity UI: https://ui.aceternity.com/components/timeline

import { useEffect, useRef, useState, type ReactNode } from 'react';
import { motion, useScroll, useTransform } from 'motion/react';

export type TimelineEntry = { id: string; title: string; content: ReactNode };

export function Timeline({ data }: { data: TimelineEntry[] }) {
  const ref = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState(0);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const observer = new ResizeObserver(() => setHeight(el.offsetHeight));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const { scrollYProgress } = useScroll({ target: ref, offset: ['start 40%', 'end 60%'] });
  const beam = useTransform(scrollYProgress, [0, 1], [0, height]);
  const opacity = useTransform(scrollYProgress, [0, 0.05], [0, 1]);

  return (
    <div ref={ref} className="relative">
      {data.map((item) => (
        <section
          key={item.id}
          aria-labelledby={`${item.id}-title`}
          className="relative grid grid-cols-[minmax(0,1fr)] gap-5 pb-16 pl-10 md:grid-cols-[minmax(0,17rem)_minmax(0,1fr)] md:gap-12 md:pb-28 md:pl-16"
        >
          <div className="relative md:sticky md:top-32 md:self-start">
            <span aria-hidden="true" className="absolute top-1 -left-10 grid size-8 place-items-center rounded-full bg-black md:-left-16 md:size-10">
              <span className="size-3.5 rounded-full border border-ink-600 bg-ink-800" />
            </span>
            <h3
              id={`${item.id}-title`}
              className="font-display text-[clamp(1.6rem,3vw,2.5rem)] leading-[1.1] font-bold tracking-[-0.03em] text-ash-400 [overflow-wrap:anywhere]"
            >
              {item.title}
            </h3>
          </div>
          <div className="min-w-0 max-w-[62ch] md:pt-2">{item.content}</div>
        </section>
      ))}
      <div
        aria-hidden="true"
        className="absolute top-0 bottom-0 left-[15px] w-[2px] overflow-hidden bg-ink-700 [mask-image:linear-gradient(to_bottom,transparent,#000_4%,#000_92%,transparent)] md:left-[19px]"
      >
        <motion.div style={{ height: beam, opacity }} className="w-full rounded-full bg-linear-to-t from-white via-ash-300 via-10% to-ink-600" />
      </div>
    </div>
  );
}

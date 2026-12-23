"use client";

import {
  memo,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { useShape } from "../lib/shape-context";
import { cn } from "../lib/utils";
import { SlidingNumber } from "./sliding-number";

/** Every range covers roughly this many intervals. */
const INTERVALS = 120;
const W = 600;
const H = 96;

export interface UsageChartProps<P extends { ts: number }> {
  label: string;
  unit?: string;
  /** Samples in ascending time order; `ts` is in seconds. */
  points: readonly P[];
  /** Seconds between samples. A longer silence breaks the line. */
  step: number;
  /** A null or non-finite value is a gap. Keep the function identity stable. */
  value: (p: P) => number | null | undefined;
  format: (n: number) => string;
  /** Scale labels. Defaults to `format`. */
  formatTick?: (n: number) => string;
  /** Time shown by the scrub readout and read to assistive tech. */
  formatTime: (ts: number) => string;
  /** Time shown under both ends of the plot. Defaults to `formatTime`. */
  formatAxisTime?: (ts: number) => string;
  /** Fixed top of the scale. Without it the scale follows `autoTop`. */
  ceiling?: number;
  /** Top of the scale for a given peak. Keep the function identity stable. */
  autoTop?: (peak: number) => number;
  /** Note beside the peak. An auto scale without one reads "auto". */
  scaleNote?: string;
  emptyMessage?: string;
  /** CSS colour of the line and area. */
  color: string;
  footer?: ReactNode;
  className?: string;
}

interface Sample {
  ts: number;
  v: number;
}

const defaultTop = (peak: number) => (peak > 0 ? peak * 1.25 : 1);

function nearest(samples: Sample[], ts: number) {
  let lo = 0;
  let hi = samples.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (samples[mid]!.ts < ts) lo = mid + 1;
    else hi = mid;
  }
  return lo > 0 && ts - samples[lo - 1]!.ts <= samples[lo]!.ts - ts ? lo - 1 : lo;
}

// Memoised so scrubbing never touches the paths.
const Ribbon = memo(function Ribbon({ line, area }: { line: string; area: string }) {
  const gradient = useId();
  return (
    <svg
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="none"
      aria-hidden="true"
      className="h-full w-full overflow-visible"
    >
      <defs>
        <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="currentColor" stopOpacity="0.22" />
          <stop offset="1" stopColor="currentColor" stopOpacity="0" />
        </linearGradient>
      </defs>
      {/* Top and midpoint reference lines match the HTML scale labels. */}
      {[0, H / 2].map((y) => (
        <line
          key={y}
          x1="0"
          x2={W}
          y1={y}
          y2={y}
          stroke="var(--border)"
          strokeOpacity="0.55"
          strokeDasharray="3 3"
          strokeWidth="1"
          vectorEffect="non-scaling-stroke"
        />
      ))}
      <path d={area} fill={`url(#${gradient})`} />
      <path
        d={line}
        fill="none"
        stroke="currentColor"
        strokeWidth="1.75"
        strokeLinejoin="round"
        strokeLinecap="round"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  );
});

/**
 * A scrubbable area chart drawn as one SVG path. Scale labels, crosshair, dot and
 * readout are HTML, so text and circles never distort with the stretched SVG.
 */
export function UsageChart<P extends { ts: number }>({
  label,
  unit,
  points,
  step,
  value,
  format,
  formatTick = format,
  formatTime,
  formatAxisTime = formatTime,
  ceiling,
  autoTop = defaultTop,
  scaleNote,
  emptyMessage = "No samples",
  color,
  footer,
  className,
}: UsageChartProps<P>) {
  const shape = useShape();
  const [hover, setHover] = useState<number | null>(null);
  const [focused, setFocused] = useState<number | null>(null);
  const frame = useRef(0);
  const pointerX = useRef(0);
  const dragging = useRef(false);
  const safeStep = Math.max(1, step || 30);

  const samples = useMemo(() => {
    const out: Sample[] = [];
    for (const p of points) {
      const v = value(p);
      if (v != null && Number.isFinite(v)) out.push({ ts: p.ts, v });
    }
    // Older samples than the window would be drawn outside the plot and count
    // toward a peak nobody can see.
    const newest = out[out.length - 1];
    if (!newest) return out;
    const start = newest.ts + safeStep - INTERVALS * safeStep;
    const first = out.findIndex((s) => s.ts >= start);
    return first > 0 ? out.slice(first) : out;
  }, [points, value, safeStep]);

  const plot = useMemo(() => {
    if (samples.length === 0) return null;
    // The window ends at the newest sample, so a young series fills from the right.
    const end = samples[samples.length - 1]!.ts + safeStep;
    const start = end - INTERVALS * safeStep;
    let peak = 0;
    let sum = 0;
    for (const s of samples) {
      if (s.v > peak) peak = s.v;
      sum += s.v;
    }
    const top = ceiling ?? autoTop(peak);
    const x = (ts: number) => ((ts - start) / (end - start)) * W;
    const y = (v: number) => H - Math.max(0, Math.min(1, v / top)) * H;

    // Break the line where samples are missing instead of drawing through the gap.
    const gap = safeStep * 1.5;
    let line = "";
    let area = "";
    samples.forEach((s, i) => {
      const px = x(s.ts).toFixed(1);
      const py = y(s.v).toFixed(1);
      const fresh = i === 0 || s.ts - samples[i - 1]!.ts > gap;
      if (fresh) {
        if (i > 0) area += `L${x(samples[i - 1]!.ts).toFixed(1)},${H}Z`;
        line += `M${px},${py}`;
        area += `M${px},${H}L${px},${py}`;
      } else {
        line += `L${px},${py}`;
        area += `L${px},${py}`;
      }
      // A lone sample has no width; give it a short dash so it is visible.
      if (fresh && (i === samples.length - 1 || samples[i + 1]!.ts - s.ts > gap)) line += "h0.01";
    });
    area += `L${x(samples[samples.length - 1]!.ts).toFixed(1)},${H}Z`;
    return { line, area, x, y, start, end, peak, avg: sum / samples.length, top };
  }, [samples, safeStep, ceiling, autoTop]);

  const last = samples.length - 1;
  const clamp = (i: number | null) => (i === null || last < 0 ? null : Math.max(0, Math.min(last, i)));
  const active = clamp(hover) ?? clamp(focused);
  const latest = samples[last];
  const shown = active !== null ? samples[active] : latest;
  const previous = active !== null && active > 0 ? samples[active - 1] : undefined;

  let delta: string | null = null;
  if (previous && shown && shown.ts - previous.ts <= safeStep * 1.5) {
    const d = shown.v - previous.v;
    const size = format(Math.abs(d));
    delta = `${size === format(0) ? "±" : d > 0 ? "+" : "−"}${size}`;
  }

  const left = plot && shown ? Math.max(0, Math.min(100, (plot.x(shown.ts) / W) * 100)) : 0;
  const top = plot && shown ? (plot.y(shown.v) / H) * 100 : 0;

  const indexAt = (element: Element, clientX: number) => {
    const box = element.getBoundingClientRect();
    if (!plot || box.width <= 0) return null;
    return nearest(samples, plot.start + ((clientX - box.left) / box.width) * (plot.end - plot.start));
  };

  const stopFrame = () => {
    cancelAnimationFrame(frame.current);
    frame.current = 0;
  };
  useEffect(() => stopFrame, []);

  const scrub = (e: PointerEvent<HTMLDivElement>) => {
    const element = e.currentTarget;
    pointerX.current = e.clientX;
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      setHover(indexAt(element, pointerX.current));
    });
  };

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (!plot || e.button !== 0) return;
    dragging.current = true;
    e.currentTarget.setPointerCapture(e.pointerId);
    // Immediate, so the focus this click causes never flashes the newest sample.
    setHover(indexAt(e.currentTarget, e.clientX));
  };

  // A tap or drag leaves the keyboard cursor where it ended. A touch that turned
  // into a page scroll is cancelled instead and never gets here.
  const onPointerUp = (e: PointerEvent<HTMLDivElement>) => {
    if (!dragging.current) return;
    dragging.current = false;
    stopFrame();
    const index = indexAt(e.currentTarget, e.clientX);
    e.currentTarget.focus({ preventScroll: true });
    setFocused(index);
    setHover(e.pointerType === "mouse" ? index : null);
  };

  const release = () => {
    dragging.current = false;
    stopFrame();
    setHover(null);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (last < 0) return;
    const current = active ?? last;
    const stride = e.shiftKey ? 10 : 1;
    let next: number | null;
    if (e.key === "ArrowLeft") next = current - stride;
    else if (e.key === "ArrowRight") next = current + stride;
    else if (e.key === "PageUp") next = current - 10;
    else if (e.key === "PageDown") next = current + 10;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = last;
    else if (e.key === "Escape" && active !== null) next = null;
    else return;
    e.preventDefault();
    stopFrame();
    setHover(null);
    setFocused(clamp(next));
  };

  const interactive = last >= 0;
  const name = unit ? `${label} (${unit})` : label;
  const valueText =
    shown && plot
      ? `${formatTime(shown.ts)}: ${format(shown.v)}${delta ? `, change ${delta}` : ""}, peak ${format(plot.peak)}, scale 0 to ${formatTick(plot.top)}`
      : undefined;

  return (
    <figure className={cn("flex min-w-0 flex-col gap-1.5", className)}>
      <figcaption className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5">
        <span className="min-w-0 truncate text-caption">
          <span className="font-medium text-foreground">{label}</span>
          {unit ? <span className="ml-1.5 text-muted-foreground">{unit}</span> : null}
        </span>
        <span className="shrink-0 text-body font-semibold text-foreground tabular-nums">
          {latest ? <SlidingNumber value={latest.v} format={format} /> : "–"}
        </span>
      </figcaption>

      <div className="grid grid-cols-[3rem_minmax(0,1fr)] gap-x-2 sm:grid-cols-[3.5rem_minmax(0,1fr)]">
        <div
          aria-hidden="true"
          className="flex flex-col justify-between text-right font-mono text-micro leading-none text-muted-foreground tabular-nums"
        >
          <span className="truncate">{plot ? formatTick(plot.top) : "–"}</span>
          <span className="truncate">{plot ? formatTick(plot.top / 2) : "–"}</span>
          <span>{formatTick(0)}</span>
        </div>

        <div
          tabIndex={interactive ? 0 : undefined}
          role={interactive ? "slider" : "img"}
          aria-label={interactive ? `${name} history (use arrow keys to inspect samples)` : `${label}: no data`}
          aria-valuemin={interactive ? 0 : undefined}
          aria-valuemax={interactive ? last : undefined}
          aria-valuenow={interactive ? (active ?? last) : undefined}
          aria-valuetext={valueText}
          className={cn(
            "relative h-24 min-w-0 touch-pan-y select-none border-b border-border/80 outline-none focus-visible:ring-2 focus-visible:ring-ring/60",
            interactive && "cursor-crosshair",
            shape.bg,
            "rounded-b-none",
          )}
          style={{ color }}
          onPointerDown={onPointerDown}
          onPointerMove={(e) => plot && scrub(e)}
          onPointerUp={onPointerUp}
          onPointerCancel={release}
          onPointerLeave={release}
          onFocus={() => {
            // Keyboard focus starts at the newest sample; pointer focus keeps its own.
            if (interactive) setFocused((i) => i ?? last);
          }}
          onBlur={() => setFocused(null)}
          onKeyDown={onKeyDown}
        >
          {plot ? (
            <Ribbon line={plot.line} area={plot.area} />
          ) : (
            <div className="flex h-full items-center justify-center border-t border-dashed border-border/50 text-caption text-muted-foreground">
              {emptyMessage}
            </div>
          )}
          {plot && active !== null && shown ? (
            <div aria-hidden="true" className="pointer-events-none absolute inset-0">
              <span className="absolute inset-y-0 w-px -translate-x-1/2 bg-current opacity-50" style={{ left: `${left}%` }} />
              <span
                className="absolute size-2 -translate-x-1/2 -translate-y-1/2 rounded-full border-[1.5px] border-card bg-current"
                style={{ left: `${left}%`, top: `${top}%` }}
              />
              {/* Shifting by its own width in step with `left` keeps the chip inside without measuring. */}
              <div
                className={cn(
                  "absolute z-10 whitespace-nowrap border border-border bg-popover px-2 py-1 text-micro text-muted-foreground tabular-nums shadow-sm",
                  shape.item,
                  top > 50 ? "top-0" : "bottom-0",
                )}
                style={{ left: `${left}%`, transform: `translateX(-${left}%)` }}
              >
                <div className="flex items-baseline gap-2">
                  <span className="text-caption font-semibold text-foreground">{format(shown.v)}</span>
                  {delta ? <span>{delta}</span> : null}
                </div>
                <time dateTime={new Date(shown.ts * 1000).toISOString()}>{formatTime(shown.ts)}</time>
              </div>
            </div>
          ) : null}
        </div>

        {plot ? (
          <div className="col-start-2 mt-1 flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 text-micro text-muted-foreground tabular-nums">
            <span>{formatAxisTime(plot.start)}</span>
            <span className="truncate">
              peak {format(plot.peak)}
              <span className="hidden sm:inline">
                {" "}
                · avg {format(plot.avg)}
                {scaleNote ? ` · ${scaleNote}` : ceiling === undefined ? " · auto" : ""}
              </span>
            </span>
            <span>{formatAxisTime(plot.end)}</span>
          </div>
        ) : null}
      </div>
      {footer}
    </figure>
  );
}

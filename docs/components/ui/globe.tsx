'use client';
// After Magic UI's globe: https://magicui.design/docs/components/globe
// Drawn on a 2D canvas instead of WebGL. The land map comes from cobe (MIT, © 2021 Shu Ding).

import { useEffect, useRef } from 'react';
import { useInView, useReducedMotion } from 'motion/react';
import { cn } from '@/lib/cn';

type Point = [x: number, y: number, z: number];

const DOTS = 11000;
const TILT = 0.38;
/** Example places, as latitude and longitude. */
const places = [
  [50.1, 8.7], [60.2, 24.9], [51.5, -0.1], [40.7, -74], [37.8, -122.4], [19.1, 72.9], [1.4, 103.8], [-23.6, -46.6], [35.7, 139.7], [-33.9, 151.2],
];

const toPoint = (lat: number, lon: number): Point => {
  const [a, b] = [(lat * Math.PI) / 180, (lon * Math.PI) / 180];
  return [Math.cos(a) * Math.sin(b), Math.sin(a), Math.cos(a) * Math.cos(b)];
};

/** Spreads dots evenly over the sphere and keeps the ones on land. */
function landPoints(image: HTMLImageElement): Point[] {
  const { naturalWidth: w, naturalHeight: h } = image;
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) return [];
  ctx.drawImage(image, 0, 0);
  const { data } = ctx.getImageData(0, 0, w, h);
  const points: Point[] = [];
  for (let i = 0; i < DOTS; i++) {
    const lat = 90 - (Math.acos(1 - (2 * (i + 0.5)) / DOTS) * 180) / Math.PI;
    const lon = ((i * 137.50776405) % 360) - 180;
    const px = Math.min(w - 1, Math.floor(((lon + 180) / 360) * w));
    const py = Math.min(h - 1, Math.floor(((90 - lat) / 180) * h));
    if (data[(py * w + px) * 4] > 127) points.push(toPoint(lat, lon));
  }
  return points;
}

export function Globe({ className }: { className?: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const land = useRef<Point[]>([]);
  const angle = useRef(-0.35);
  const dragFrom = useRef<number | null>(null);
  const visible = useInView(ref);
  const still = useReducedMotion();

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx || !visible) return;
    const size = canvas.offsetWidth;
    const ratio = Math.min(devicePixelRatio, 2);
    canvas.width = canvas.height = size * ratio;
    const r = size * 0.44;
    const c = size / 2;
    const markers = places.map(([lat, lon]) => toPoint(lat, lon));
    let frame = 0;
    let last = performance.now();
    let stopped = false;

    const project = ([x, y, z]: Point) => {
      const [sin, cos] = [Math.sin(angle.current), Math.cos(angle.current)];
      const x1 = x * cos + z * sin;
      const z1 = z * cos - x * sin;
      return [c + x1 * r, c - (y * Math.cos(TILT) - z1 * Math.sin(TILT)) * r, y * Math.sin(TILT) + z1 * Math.cos(TILT)];
    };

    const draw = (now: number) => {
      if (dragFrom.current === null && !still) angle.current += Math.min(now - last, 50) * 0.00012;
      last = now;
      ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
      ctx.clearRect(0, 0, size, size);

      const halo = ctx.createRadialGradient(c, c, r * 0.96, c, c, size / 2);
      halo.addColorStop(0, '#ffffff38');
      halo.addColorStop(1, '#ffffff00');
      ctx.fillStyle = halo;
      ctx.fillRect(0, 0, size, size);
      const body = ctx.createRadialGradient(c, c - r, 0, c, c, r * 1.3);
      body.addColorStop(0, '#2c2c2c');
      body.addColorStop(1, '#0a0a0a');
      ctx.fillStyle = body;
      ctx.beginPath();
      ctx.arc(c, c, r, 0, Math.PI * 2);
      ctx.fill();

      ctx.fillStyle = '#fff';
      for (const point of land.current) {
        const [x, y, depth] = project(point);
        if (depth <= 0.02) continue;
        ctx.globalAlpha = 0.12 + depth * 0.5;
        const dot = 0.8 + depth * 1.1;
        ctx.fillRect(x - dot / 2, y - dot / 2, dot, dot);
      }
      for (const marker of markers) {
        const [x, y, depth] = project(marker);
        if (depth <= 0.05) continue;
        ctx.globalAlpha = 0.22 * depth;
        ctx.beginPath();
        ctx.arc(x, y, 11, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = Math.min(1, depth * 2);
        ctx.beginPath();
        ctx.arc(x, y, 3.6, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.globalAlpha = 1;
      if (!stopped) frame = requestAnimationFrame(draw);
    };

    if (land.current.length === 0) {
      const image = new Image();
      image.onload = () => (land.current = landPoints(image));
      image.src = '/land.png';
    }
    frame = requestAnimationFrame(draw);
    return () => {
      stopped = true;
      cancelAnimationFrame(frame);
    };
  }, [still, visible]);

  return (
    <canvas
      ref={ref}
      aria-hidden="true"
      className={cn('aspect-square cursor-grab touch-pan-y active:cursor-grabbing', className)}
      onPointerDown={(e) => {
        dragFrom.current = e.clientX;
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={(e) => {
        if (dragFrom.current === null) return;
        angle.current += (e.clientX - dragFrom.current) / 240;
        dragFrom.current = e.clientX;
      }}
      onPointerUp={() => (dragFrom.current = null)}
      onPointerCancel={() => (dragFrom.current = null)}
    />
  );
}

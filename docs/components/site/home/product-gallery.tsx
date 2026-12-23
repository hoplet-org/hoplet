'use client';

import { useRef, useState } from 'react';
import { ChartNoAxesCombined, Database, FileCode, LayoutGrid, Maximize2, X, ZoomIn, ZoomOut } from 'lucide-react';

const views = [
  { id: 'overview', title: 'Overview', icon: ChartNoAxesCombined, alt: 'Overview with one failed app, the reason it stopped, and server usage' },
  { id: 'catalog', title: 'Catalog', icon: LayoutGrid, alt: 'Hoplet app catalog with templates, resource limits and deploy actions' },
  { id: 'database', title: 'Databases', icon: Database, alt: 'New database dialog with five engine choices' },
  { id: 'spec', title: 'hoplet.toml', icon: FileCode, alt: 'Project file with two services' },
];

export function ProductGallery() {
  const [active, setActive] = useState(0);
  const [zoomed, setZoomed] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  const { id, alt } = views[active];
  const src = `/product/${id}.webp`;
  const Zoom = zoomed ? ZoomOut : ZoomIn;

  return (
    <section id="dashboard" className="gallery" aria-label="Hoplet dashboard screenshots">
      <div className="gallery-bar">
        <div role="radiogroup" aria-label="Dashboard view">
          {views.map(({ id, title, icon: Icon }, i) => (
            <label key={title}>
              <input className="sr-only" type="radio" name="dashboard-view" value={id}
                checked={active === i} onChange={() => setActive(i)} />
              <Icon size={16} aria-hidden />{title}
            </label>
          ))}
        </div>
        <button type="button" aria-label="Expand screenshot" onClick={() => dialog.current?.showModal()}>
          <Maximize2 size={17} aria-hidden />
        </button>
      </div>
      <button type="button" className={`capture ${id}`} onClick={() => dialog.current?.showModal()}>
        <img src={src} width="1360" height="820" alt={alt} />
      </button>
      <p className="mt-3 text-sm text-ash-300 sm:hidden" aria-live="polite">{alt}. Tap to expand.</p>
      <dialog ref={dialog} aria-label={alt} onClose={() => setZoomed(false)} onClick={event => {
        if (event.target === event.currentTarget) dialog.current?.close();
      }}>
        <div className="flex justify-end">
          <button type="button" aria-label={zoomed ? 'Fit to screen' : 'Zoom in'} onClick={() => setZoomed(!zoomed)}><Zoom size={20} /></button>
          <button type="button" aria-label="Close screenshot" onClick={() => dialog.current?.close()}><X size={20} /></button>
        </div>
        <div className="full-capture" tabIndex={zoomed ? 0 : -1}>
          <img className={zoomed ? 'max-w-none' : 'w-full'} src={src} alt={alt} width="1360" height="820" />
        </div>
      </dialog>
    </section>
  );
}

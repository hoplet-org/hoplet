'use client';

import { useRef, useState } from 'react';
import { ChartNoAxesCombined, Database, FileCode, LayoutGrid, Maximize2, X } from 'lucide-react';

const views = [
  { id: 'overview', title: 'Overview', icon: ChartNoAxesCombined, alt: 'Rig overview with live host metrics, three running apps and two databases across Atlas and Relay' },
  { id: 'catalog', title: 'Catalog', icon: LayoutGrid, alt: 'Rig app catalog with templates, resource limits and deploy actions' },
  { id: 'database', title: 'Databases', icon: Database, alt: 'New database dialog with five engine choices in the Atlas project' },
  { id: 'spec', title: 'rig.toml', icon: FileCode, alt: 'Atlas project configuration with two container services' },
];

export function ProductGallery() {
  const [active, setActive] = useState(0);
  const dialog = useRef<HTMLDialogElement>(null);
  const { id, alt } = views[active];
  const src = `/product/${id}.webp`;
  return (
    <section className="gallery" aria-label="Rig dashboard screenshots">
      <div className="gallery-bar">
        {views.map(({ title, icon: Icon }, i) => (
          <button key={title} type="button" aria-pressed={active === i} onClick={() => setActive(i)}>
            <Icon size={16} />{title}
          </button>
        ))}
        <button type="button" aria-label="Expand screenshot" onClick={() => dialog.current?.showModal()}>
          <Maximize2 size={16} />
        </button>
      </div>
      <button type="button" className="capture" onClick={() => dialog.current?.showModal()}>
        <img key={id} src={src} width="1360" height="820" alt={alt} />
      </button>
      <dialog ref={dialog} aria-label={alt} onClick={event => {
        if (event.target === event.currentTarget) dialog.current?.close();
      }}>
        <button type="button" aria-label="Close screenshot" onClick={() => dialog.current?.close()}><X /></button>
        <div className="full-capture" tabIndex={0}><img src={src} alt={alt} width="1360" height="820" /></div>
      </dialog>
    </section>
  );
}

import Link from 'next/link';
import { ArrowRight, BookOpen, ChevronRight, MemoryStick, Monitor, Terminal, Workflow } from 'lucide-react';
import { site } from '@/lib/site';
import { ProductGallery } from './product-gallery';
import { ServerStack } from './server-stack';

const highlights = [
  { icon: Monitor, label: 'Rig Desktop', detail: 'All servers in one app', href: '#desktop' },
  { icon: Terminal, label: 'CLI', detail: 'Deploy a local folder', href: '/docs/cli/' },
  { icon: Workflow, label: 'MCP server', detail: 'Agents can check logs', href: '/docs/mcp/' },
  { icon: MemoryStick, label: '16.9 MiB RAM', detail: 'rig-server at idle', href: '#memory' },
];

export function Hero() {
  return (
    <>
      <section aria-labelledby="hero-title" className="launch">
        <div className="launch-inner">
          <div className="launch-copy">
            <Link href="/changelog/" className="release hero-in">
              <span /> Rig v{site.version} <ChevronRight size={14} />
            </Link>
            <h1 id="hero-title" className="hero-in font-display">
              Deploy to<br /> your own<br /> Linux box.
            </h1>
            <p className="hero-in">
              Run apps and databases on a VPS or a machine at home. Push to Git or run <code>rig up</code> to deploy straight from your laptop.
            </p>
            <div className="launch-actions hero-in">
              <Link href="/docs/installation/">Install Rig <ArrowRight size={18} /></Link>
              <Link href="/docs/"><BookOpen size={17} /> Read the docs</Link>
            </div>
          </div>
          <ServerStack />
        </div>
      </section>
      <nav className="highlights" aria-label="Rig highlights">
        {highlights.map(({ icon: Icon, label, detail, href }) => (
          <Link key={href} href={href}>
            <Icon size={19} aria-hidden />
            <span>{label}</span>
            <small>{detail}</small>
          </Link>
        ))}
      </nav>
      <div className="console-preview mx-auto max-w-[1200px] px-5 sm:px-8">
        <ProductGallery />
      </div>
    </>
  );
}

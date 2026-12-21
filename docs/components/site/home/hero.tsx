import Link from 'next/link';
import { ArrowDown, ArrowRight } from 'lucide-react';
import { site } from '@/lib/site';
import { DeploymentExample } from './deployment-example';
import { ProductGallery } from './product-gallery';

export function Hero() {
  return (
    <>
      <section aria-labelledby="hero-title" className="launch">
        <div>
          <h1 id="hero-title" className="font-display">Deploy apps on your own Linux server.</h1>
          <p>
            Push to Git or run <code className="whitespace-nowrap">rig up</code> from your laptop.
            Rig handles HTTPS and gives you a browser dashboard for your apps and databases.
          </p>
          <div className="launch-actions">
            <Link href={site.sourceInstallHref}>Build from source <ArrowRight size={17} /></Link>
            <a href="#dashboard">See the dashboard <ArrowDown size={16} /></a>
          </div>
        </div>
        <DeploymentExample />
      </section>
      <ProductGallery />
    </>
  );
}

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
            Push to Git, run <code className="whitespace-nowrap">rig up</code> in a folder, or ask your coding agent.
            Rig builds your app, checks that it works and serves it over HTTPS.
          </p>
          <div className="launch-actions">
            <Link href="/download/">Get Rig <ArrowRight size={17} /></Link>
            <a href="#dashboard">See the dashboard <ArrowDown size={16} /></a>
          </div>
        </div>
        <DeploymentExample />
      </section>
      <ProductGallery />
    </>
  );
}

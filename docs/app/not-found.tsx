import Link from 'next/link';
import { SiteHeader } from '@/components/site/site-header';
import { SiteFooter } from '@/components/site/site-footer';
import { RigMark } from '@/components/rig-logo';

export default function NotFound() {
  return (
    <div className="site flex min-h-screen flex-col bg-basalt-900 text-porcelain">
      <SiteHeader />
      <main id="main" className="flex flex-1 items-center">
        <div className="mx-auto flex w-full max-w-[1200px] flex-col items-start gap-6 px-5 py-28 sm:px-8">
          <RigMark className="size-10 text-basalt-600" squareClassName="fill-mulberry" />
          <p className="font-mono text-[13px] text-mist-400">404</p>
          <h1 className="font-display text-[clamp(2.25rem,5vw,3.5rem)] leading-[1.02] font-semibold tracking-[-0.02em]">
            There&rsquo;s nothing at this address.
          </h1>
          <div className="flex flex-wrap gap-x-6 gap-y-3 text-[15px]">
            <Link href="/" className="font-medium text-porcelain underline-offset-4 hover:underline">
              Go to the home page
            </Link>
            <Link href="/docs/" className="text-mist-400 underline-offset-4 hover:text-porcelain hover:underline">
              Search the docs
            </Link>
          </div>
        </div>
      </main>
      <SiteFooter />
    </div>
  );
}

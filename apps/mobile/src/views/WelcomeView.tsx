import { ArrowRight, Box, Database, GitBranch, Server, ShieldCheck } from 'lucide-react'
import { useRef, useState } from 'react'
import { Logo } from '@hoplet/ui/app/logo'
import { Button } from '@hoplet/ui/button'

const slides = [
  {
    title: 'Your server, in your pocket.',
    copy: 'Push to Git and Hoplet builds your app, sets up HTTPS and keeps it running on your own server.',
    icons: [GitBranch, Server, ShieldCheck],
  },
  {
    title: 'See how it’s running.',
    copy: 'Check CPU, memory and disk usage. See which apps and databases need your attention.',
    icons: [Box, Database],
  },
  {
    title: 'Stay in control.',
    copy: 'Restart an app or stop a database from your phone. Pair each server with the access you choose.',
    icons: [Server, Box, Database],
  },
]

export function WelcomeView({ onStart }: { onStart: () => void }) {
  const track = useRef<HTMLDivElement>(null)
  const [page, setPage] = useState(0)
  const last = page === slides.length - 1
  function goTo(index: number) {
    const el = track.current!
    el.scrollTo({ left: el.clientWidth * index })
  }
  return (
    <main className="welcome app-shell">
      <header className="flex items-center gap-2 px-6 text-title font-semibold tracking-tight">
        <Logo className="size-9" /> Hoplet
        <Button variant="ghost" className="ml-auto h-11 text-muted-foreground" onClick={onStart}>
          Skip
        </Button>
      </header>
      <div
        className="tour"
        ref={track}
        aria-label="About Hoplet"
        aria-roledescription="carousel"
        onScroll={({ currentTarget: el }) => setPage(Math.round(el.scrollLeft / el.clientWidth))}
      >
        {slides.map(({ title, copy, icons }, index) => (
          <section key={title} aria-hidden={page !== index}>
            <div className="illustration" aria-hidden>
              {index === 0 ? (
                <div className="pipeline">
                  {icons.map((Icon) => (
                    <Icon key={Icon.displayName} />
                  ))}
                </div>
              ) : index === 1 ? (
                <div className="sample">
                  <div className="flex justify-between">
                    <span>CPU</span>24%
                  </div>
                  <svg viewBox="0 0 240 72" fill="none" className="mt-4 w-full">
                    <path d="M0 18H240M0 36H240M0 54H240" stroke="currentColor" opacity=".12" strokeDasharray="3 3" />
                    <path
                      d="M0 58L20 49L34 52L49 30L66 43L75 40L88 44L113 9L125 27L144 21L162 41L178 38L190 51L207 31L220 39L240 34"
                      stroke="currentColor"
                      strokeWidth="2.5"
                      strokeLinejoin="round"
                    />
                  </svg>
                </div>
              ) : (
                <div className="sample divide-y divide-border py-1!">
                  {icons.map((Icon, i) => (
                    <div key={i} className="flex items-center gap-3 py-3">
                      <Icon size={17} />
                      {['Production', 'Web app', 'PostgreSQL'][i]}
                      <span className="ml-auto size-2 rounded-full bg-current" />
                    </div>
                  ))}
                </div>
              )}
            </div>
            <h1>{title}</h1>
            <p>{copy}</p>
          </section>
        ))}
      </div>
      <footer className="px-6">
        <div className="mb-4 flex justify-center">
          {slides.map(({ title }, i) => (
            <button
              key={title}
              aria-label={title}
              aria-current={page === i ? 'step' : undefined}
              className="grid size-11 place-items-center"
              onClick={() => goTo(i)}
            >
              <span className="tour-dot" />
            </button>
          ))}
        </div>
        <Button
          className="h-13 w-full rounded-2xl"
          trailingIcon={ArrowRight}
          onClick={() => (last ? onStart() : goTo(page + 1))}
        >
          <span aria-live="polite" key={String(last)} className="cta-label">
            {last ? 'Get started' : 'Next'}
          </span>
        </Button>
      </footer>
    </main>
  )
}

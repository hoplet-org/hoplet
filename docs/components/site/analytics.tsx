'use client';

import { useEffect, useState } from 'react';
import { site } from '@/lib/site';

const id = 'G-R6HK7906YM';
const preference = 'hoplet-site-analytics';
const campaignKeys = [
  'utm_source', 'utm_medium', 'utm_campaign', 'utm_id', 'utm_term', 'utm_content',
  'utm_source_platform', 'utm_creative_format', 'utm_marketing_tactic',
];
let started = false;

function startAnalytics() {
  if (started) return;
  started = true;
  const browser = window as Window & { dataLayer?: unknown[] };
  const queue = browser.dataLayer ??= [];
  function gtag(..._args: unknown[]) {
    queue.push(arguments);
  }
  const location = new URL(window.location.pathname, site.url);
  const params = new URLSearchParams(window.location.search);
  for (const key of campaignKeys) {
    const value = params.get(key);
    if (value) location.searchParams.set(key, value);
  }
  gtag('js', new Date());
  // GA4 enhanced measurement owns history changes. Do not also emit route events.
  gtag('config', id, {
    page_location: location.href,
    page_referrer: document.referrer.split(/[?#]/)[0],
    allow_google_signals: false,
    allow_ad_personalization_signals: false,
  });
  const script = document.createElement('script');
  script.async = true;
  script.src = 'https://www.googletagmanager.com/gtag/js?id=' + id;
  document.head.appendChild(script);
}

export function AnalyticsSettings({ className }: { className?: string }) {
  const [enabled, setEnabled] = useState(false);
  useEffect(() => setEnabled(location.origin === site.url), []);
  if (!enabled) return null;
  return (
    <button type="button" className={className} onClick={() => window.dispatchEvent(new Event('hoplet:analytics'))}>
      Analytics settings
    </button>
  );
}

export function SiteAnalytics() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (window.location.origin !== site.url) return;
    const settings = () => setOpen(true);
    try {
      const choice = localStorage.getItem(preference);
      if (choice === 'yes') startAnalytics();
      if (!choice) setOpen(true);
    } catch {
      // Storage is blocked. Leave analytics off until explicitly enabled.
    }
    window.addEventListener('hoplet:analytics', settings);
    return () => window.removeEventListener('hoplet:analytics', settings);
  }, []);

  function choose(allow: boolean) {
    setOpen(false);
    try {
      localStorage.setItem(preference, allow ? 'yes' : 'no');
    } catch {
      // Apply the choice to this page even if storage is unavailable.
    }
    if (allow) startAnalytics();
    else if (started) {
      Object.assign(window, { ['ga-disable-' + id]: true });
      location.reload();
    }
  }

  if (!open) return null;
  return (
    <aside aria-label="Website analytics" className="fixed inset-x-4 bottom-4 z-[100] max-w-sm rounded-2xl border border-ink-700 bg-ink-950 p-5 text-sm text-paper shadow-xl sm:left-auto sm:right-6">
      <p className="font-semibold">Allow analytics cookies?</p>
      <p className="mt-2 leading-relaxed text-ash-300">
        We use Google Analytics to see how visitors find Hoplet and which pages they read.
        You can change your choice under Analytics settings at the bottom of the page.
      </p>
      <div className="mt-4 flex gap-3">
        {['Decline', 'Allow'].map((label) => (
          <button key={label} type="button" className="min-h-11 flex-1 rounded-full border border-ink-600 hover:bg-ink-800"
            onClick={() => choose(label === 'Allow')}>{label}</button>
        ))}
      </div>
    </aside>
  );
}

'use client';

import { useEffect, useRef, useState } from 'react';
import { Check, Copy, FileText, MessageSquare, SquarePen } from 'lucide-react';

const actionCls =
  'inline-flex min-h-9 items-center gap-1.5 rounded-md px-2.5 text-[13px] font-medium text-muted-foreground transition-colors duration-150 hover:bg-hover hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring';

/** Copy a page as Markdown, open the raw file, hand it to Claude, or fix it on GitHub. */
export function PageActions({ markdownUrl, editUrl }: { markdownUrl: string; editUrl?: string }) {
  const [status, setStatus] = useState<'idle' | 'copied' | 'failed'>('idle');
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
  }, []);

  async function copy() {
    if (timer.current) clearTimeout(timer.current);
    try {
      const response = await fetch(markdownUrl);
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      await navigator.clipboard.writeText(await response.text());
      setStatus('copied');
    } catch {
      setStatus('failed');
    }
    timer.current = setTimeout(() => setStatus('idle'), 2500);
  }

  function askClaude() {
    const page = new URL(markdownUrl, window.location.origin).href;
    const prompt = `Read ${page} and help me with it.`;
    window.open(`https://claude.ai/new?q=${encodeURIComponent(prompt)}`, '_blank', 'noopener,noreferrer');
  }

  return (
    <div className="not-prose -mt-6 mb-4 border-b border-border pb-2">
      <div className="-ml-2.5 flex flex-wrap items-center gap-x-1">
      <button type="button" onClick={copy} className={actionCls}>
        {status === 'copied' ? <Check className="size-3.5" aria-hidden /> : <Copy className="size-3.5" aria-hidden />}
        <span aria-live="polite">
          {status === 'copied' ? 'Copied' : status === 'failed' ? 'Copy failed. Open the Markdown.' : 'Copy page'}
        </span>
      </button>
      <a href={markdownUrl} className={actionCls}>
        <FileText className="size-3.5" aria-hidden />
        Markdown
      </a>
      <button type="button" onClick={askClaude} className={actionCls}>
        <MessageSquare className="size-3.5" aria-hidden />
        Ask Claude
      </button>
      {editUrl && (
        <a href={editUrl} className={`${actionCls} max-sm:hidden`}>
          <SquarePen className="size-3.5" aria-hidden />
          Edit
        </a>
      )}
      </div>
    </div>
  );
}

'use client';

import { useEffect, useRef, useState, type ReactNode } from 'react';
import { AnimatePresence, motion, useInView, useReducedMotion } from 'motion/react';
import { Bot, Check, Pause, Play } from 'lucide-react';
import { AIPrompt } from '@/components/ui/ai-prompt';
import { AgentSteps, WaveText, type AgentStep } from '@/components/ui/ai-steps';
import { DemoPointer } from '@/components/ui/pointer';

type Tool = { name: string; result: string; log: string[] };
type Session = {
  prompt: string;
  thought: string;
  tools: Tool[];
  answer: string;
  change?: { path: string; from: string; to: string };
  finish: string;
};

const planned: Tool = { name: 'hoplet_plan_config', result: 'Needs your approval', log: ['checking the change against revision 4', 'plan pl_7c1e is ready'] };
const applied: Tool = { name: 'hoplet_apply_config', result: 'Applied as revision 5', log: ['applying plan pl_7c1e', 'revision 4 → 5'] };

const sessions: Session[] = [
  {
    prompt: 'Give me a two-hour preview of the checkout branch with a fresh Postgres database.',
    thought: 'I’ll check the branch and create an isolated preview.',
    tools: [
      { name: 'list_github_branches', result: 'Found checkout', log: ['acme/web', 'main, checkout'] },
      { name: 'create_ephemeral_preview', result: 'Preview created', log: ['branch: checkout, ttl_seconds: 7200', 'database: postgres'] },
      { name: 'list_previews', result: 'Checkout is live', log: ['https://checkout.example.com'] },
    ],
    answer: 'Open https://checkout.example.com to test checkout. It has its own empty Postgres database.',
    finish: 'Hoplet will remove the preview in two hours.',
  },
  {
    prompt: 'Can Hoplet manage the containers on my VPS? Show me what would change.',
    thought: 'I’ll look for existing containers and run a dry run.',
    tools: [
      { name: 'discover_containers', result: 'Found Grafana', log: ['grafana • Docker • port 3000'] },
      { name: 'preview_adopt', result: 'Data volume preserved', log: ['container_id: grafana', 'mount: /var/lib/grafana'] },
    ],
    answer: 'Hoplet can manage Grafana on port 3000 and keep its existing data volume.',
    finish: 'This was a dry run. Grafana is still running unchanged.',
  },
  {
    prompt: 'Why does acme/web keep restarting?',
    thought: 'I’ll check the latest incident and see how much memory is available.',
    tools: [
      { name: 'diagnose_app', result: 'Memory limit reached', log: ['acme/web: OOM kill', 'limit: 512 MB'] },
      { name: 'system_status', result: 'Room to raise the limit', log: ['available memory: 2 GB'] },
      planned,
    ],
    answer: 'The app hit its memory limit. I suggest raising it to 1 GB and watching the next run.',
    change: { path: 'services.web.memory.max', from: '512M', to: '1G' },
    finish: 'The new memory limit is 1 GB.',
  },
];

/** Every moment of a session in order, with how long it lasts. */
type Beat = { at: 'type' | 'send' | 'think' | 'tool' | 'answer' | 'ask' | 'reach' | 'press' | 'approved' | 'apply' | 'finish'; ms: number; tool?: number; line?: number };

const readingTime = (text: string) => text.split(' ').length * 45;

function beatsFor({ prompt, thought, tools, answer, finish, change }: Session): Beat[] {
  const lines = (at: 'tool' | 'apply', tool: Tool, index: number): Beat[] =>
    [...tool.log.keys(), tool.log.length].map((line) => ({ at, tool: index, line, ms: line === 0 ? 450 : line === tool.log.length ? 750 : 480 }));
  const approval: Beat[] = change ? [
    { at: 'ask', ms: 900 },
    { at: 'reach', ms: 1350 },
    { at: 'press', ms: 260 },
    { at: 'approved', ms: 800 },
    ...lines('apply', applied, 0),
  ] : [];
  return [
    { at: 'type', ms: prompt.length * 38 + 500 },
    { at: 'send', ms: 260 },
    { at: 'think', ms: readingTime(thought) + 900 },
    ...tools.flatMap((tool, i) => lines('tool', tool, i)),
    { at: 'answer', ms: readingTime(answer) + 500 },
    ...approval,
    { at: 'finish', ms: readingTime(finish) + 3200 },
  ];
}
const timelines = sessions.map(beatsFor);

/** Plays each session, then moves to the next one, for as long as it's on screen. */
export function AgentSession() {
  const root = useRef<HTMLElement>(null);
  const [{ run, beat }, setPosition] = useState({ run: 0, beat: 0 });
  const [typed, setTyped] = useState(0);
  const [paused, setPaused] = useState(false);
  const visible = useInView(root, { amount: 0.3 });
  const still = useReducedMotion();

  const index = run % sessions.length;
  const session = sessions[index];
  const beats = timelines[index];
  const playing = visible && !paused && !still;
  const now = beats[beat];

  useEffect(() => {
    if (!playing) return;
    const timer = setTimeout(() => {
      const last = beat === beats.length - 1;
      if (last) setTyped(0);
      setPosition(last ? { run: run + 1, beat: 0 } : { run, beat: beat + 1 });
    }, now.ms);
    return () => clearTimeout(timer);
  }, [playing, run, beat, beats, now]);

  useEffect(() => {
    if (!playing || now.at !== 'type' || typed >= session.prompt.length) return;
    // The first letter waits for the previous conversation to clear.
    const timer = setTimeout(() => setTyped(typed + 1), typed === 0 ? 420 : 34);
    return () => clearTimeout(timer);
  }, [playing, now, typed, session]);

  // With reduced motion, show the finished conversation and leave it there.
  const shown = still ? beats.length - 1 : beat;
  const at = beats[shown].at;

  return (
    <figure ref={root} className="agent-session" data-paused={!playing || undefined} data-beat={at}>
      <figcaption>
        <span>Your coding agent <small>Example</small></span>
        {!still && (
          <button type="button" aria-label={paused ? 'Play example' : 'Pause example'} onClick={() => setPaused(!paused)}>
            {paused ? <Play size={14} fill="currentColor" aria-hidden /> : <Pause size={14} fill="currentColor" aria-hidden />}
          </button>
        )}
      </figcaption>
      <p className="sr-only">
        {session.prompt} {session.answer} {session.finish}
      </p>
      <div aria-hidden="true" className="flex min-h-0 flex-1 flex-col">
        <div className="agent-transcript">
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              key={run}
              className="h-full"
              exit={{ opacity: 0, y: -28, filter: 'blur(6px)', transition: { duration: 0.45, ease: [0.4, 0, 1, 1] } }}
            >
              <Conversation session={session} beats={beats} beat={shown} />
            </motion.div>
          </AnimatePresence>
        </div>
        <div className="px-3 pb-3">
          <AIPrompt
            text={at === 'type' || at === 'send' ? session.prompt.slice(0, typed) : ''}
            placeholder={at === 'type' || at === 'finish' ? 'Ask your agent' : ['ask', 'reach', 'press'].includes(at) ? 'Waiting for your approval' : 'Working on it'}
            responding={!['type', 'send', 'finish'].includes(at)}
            pressed={at === 'send'}
          />
        </div>
      </div>
    </figure>
  );
}

function Conversation({ session, beats, beat }: { session: Session; beats: Beat[]; beat: number }) {
  const box = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const [offset, setOffset] = useState(0);

  // Glide up as the conversation outgrows its window.
  useEffect(() => {
    if (!box.current || !content.current) return;
    const observer = new ResizeObserver(() => setOffset(Math.min(0, box.current!.clientHeight - content.current!.offsetHeight)));
    observer.observe(content.current);
    observer.observe(box.current);
    return () => observer.disconnect();
  }, []);

  const now = beats[beat];
  const reached = (at: Beat['at']) => beat >= beats.findIndex((b) => b.at === at);
  const passed = (at: Beat['at']) => beat > beats.findLastIndex((b) => b.at === at);

  const steps = session.tools.flatMap((tool, i): AgentStep[] => {
    if (!reached('tool') || (now.at === 'tool' && i > now.tool!)) return [];
    return [toStep(tool, i, now.at === 'tool' && i === now.tool ? now.line! : null)];
  });
  const approved = reached('approved');

  return (
    <div ref={box} className="h-full">
      <motion.div ref={content} animate={{ y: offset }} transition={{ type: 'spring', stiffness: 90, damping: 20 }} className="flex flex-col gap-4 py-5">
        {reached('think') && (
          <Enter className="agent-question">{session.prompt}</Enter>
        )}
        {reached('think') && (
          <Enter className="agent-thought" delay={0.25}>
            <AnimatePresence initial={false} mode="popLayout">
              {passed('think') ? (
                <motion.p key="done" initial={{ opacity: 0 }} animate={{ opacity: 1 }}>Checked with Hoplet</motion.p>
              ) : (
                <motion.div key="thinking" exit={{ opacity: 0, height: 0, transition: { duration: 0.35 } }} className="overflow-hidden">
                  <WaveText text="Thinking" className="text-paper" />
                  <p className="mt-1.5 border-l-2 border-ink-700 pl-3.5"><Words text={session.thought} delay={0.35} /></p>
                </motion.div>
              )}
            </AnimatePresence>
          </Enter>
        )}
        {steps.length > 0 && <Enter><AgentSteps steps={steps} /></Enter>}
        {reached('answer') && <Reply text={session.answer} />}
        {session.change && reached('ask') && (
          <Enter className="agent-plan">
            <h3 className="font-display">Change to acme</h3>
            <p>{approved ? 'hoplet.toml' : 'In your Hoplet dashboard, waiting for you'}</p>
            <pre>
              <code>
                <span>{session.change.path}</span>
                {'\n'}
                <del>{session.change.from}</del> → <ins>{session.change.to}</ins>
              </code>
            </pre>
            <div className="relative h-11">
              <AnimatePresence initial={false}>
                {approved ? (
                  <motion.p key="done" initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.15 }} className="agent-result">
                    <Check size={18} /> You approved this
                  </motion.p>
                ) : (
                  <motion.div key="ask" exit={{ opacity: 0, transition: { duration: 0.2 } }} className="agent-actions">
                    <motion.span animate={{ scale: now.at === 'press' ? 0.95 : 1 }} transition={{ duration: 0.12 }}>Approve change</motion.span>
                    <span>Reject</span>
                  </motion.div>
                )}
              </AnimatePresence>
              <div className="absolute top-0 left-0 h-11 w-[150px]">
                <AnimatePresence>
                  {(now.at === 'reach' || now.at === 'press') && <DemoPointer pressed={now.at === 'press'} />}
                </AnimatePresence>
              </div>
            </div>
          </Enter>
        )}
        {session.change && reached('apply') && (
          <Enter><AgentSteps steps={[toStep(applied, 0, now.at === 'apply' ? now.line! : null)]} /></Enter>
        )}
        {reached('finish') && <Reply text={session.finish} />}
      </motion.div>
    </div>
  );
}

/** `line` is how many log lines have arrived, or null once the tool has finished. */
function toStep(tool: Tool, i: number, line: number | null): AgentStep {
  return {
    id: String(i),
    label: tool.name,
    result: tool.result,
    status: line === null ? 'done' : 'running',
    lines: tool.log.slice(0, line ?? tool.log.length),
  };
}

function Enter({ children, className, delay = 0 }: { children: ReactNode; className?: string; delay?: number }) {
  return (
    <motion.div
      className={className}
      initial={{ opacity: 0, y: 14 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.45, delay, ease: [0.23, 1, 0.32, 1] }}
    >
      {children}
    </motion.div>
  );
}

function Reply({ text }: { text: string }) {
  return (
    <Enter className="agent-reply">
      <Bot />
      <p><Words text={text} /></p>
    </Enter>
  );
}

function Words({ text, delay = 0 }: { text: string; delay?: number }) {
  return text.split(' ').map((word, i) => (
    <span key={i} className="agent-word" style={{ animationDelay: `${delay * 1000 + i * 45}ms` }}>{word} </span>
  ));
}

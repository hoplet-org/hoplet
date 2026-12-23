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
  change: { path: string; from: string; to: string };
  finish: string;
};

const planned: Tool = { name: 'hoplet_plan_config', result: 'Needs your approval', log: ['checking the change against revision 4', 'plan pl_7c1e is ready'] };
const applied: Tool = { name: 'hoplet_apply_config', result: 'Applied as revision 5', log: ['applying plan pl_7c1e', 'revision 4 → 5'] };

const sessions: Session[] = [
  {
    prompt: 'Why does acme/web keep restarting?',
    thought: 'I’ll check its last crash first, then see whether memory or an error in the logs explains it.',
    tools: [
      { name: 'get_app', result: 'Ran out of memory', log: ['app: "acme/web"', 'last crash: ran out of memory (limit 512 MB)'] },
      { name: 'get_metrics', result: 'Climbs to 512 MB, then drops', log: ['target: "acme/web", range: "1h"', 'memory peak 512 MB, limit 512 MB'] },
      { name: 'app_logs', result: 'Report job loads every order', log: ['app: "acme/web", grep: "report"', '09:31:40 report: loading 48215 orders', '09:52:11 report: loading 48231 orders'] },
      planned,
    ],
    answer: 'It runs out of memory whenever the report job loads all your orders. A 1\u00a0GB limit stops the crashes.',
    change: { path: 'services.web.memory.max', from: '512M', to: '1G' },
    finish: 'Done. The web app now has a 1\u00a0GB limit.',
  },
  {
    prompt: 'The last deploy of acme/api failed. Why?',
    thought: 'I need the failed deployment’s id before I can read its logs, so I’ll list the recent ones.',
    tools: [
      { name: 'list_deployments', result: 'Newest failed', log: ['app: "acme/api"', 'd41f  failed  6 minutes ago', '9b02  live    yesterday'] },
      { name: 'deployment_logs', result: 'DATABASE_URL is not set', log: ['deployment_id: "d41f"', 'Error: DATABASE_URL is not set', 'health check failed, keeping 9b02'] },
      planned,
    ],
    answer: 'The new version stops because DATABASE_URL isn’t set. The previous one is still serving. I can link the variable to your Postgres database.',
    change: { path: 'services.api.env.DATABASE_URL', from: 'not set', to: '${databases.db.url}' },
    finish: 'Done. DATABASE_URL is set, so you can deploy again.',
  },
  {
    prompt: 'Back up the acme database every day',
    thought: 'Backup schedules live in hoplet.toml. I’ll read the current file so I only change that part.',
    tools: [
      { name: 'hoplet_read_config', result: 'No backup schedule', log: ['project: "acme"', '[databases.db] engine = "postgres"'] },
      planned,
    ],
    answer: 'There’s no schedule yet. This takes one backup a day and keeps the latest seven.',
    change: { path: 'databases.db.backups', from: 'none', to: '{ schedule = "daily", keep = 7 }' },
    finish: 'Done. Hoplet will back up the database every day.',
  },
];

/** Every moment of a session in order, with how long it lasts. */
type Beat = { at: 'type' | 'send' | 'think' | 'tool' | 'answer' | 'ask' | 'reach' | 'press' | 'approved' | 'apply' | 'finish'; ms: number; tool?: number; line?: number };

const readingTime = (text: string) => text.split(' ').length * 45;

function beatsFor({ prompt, thought, tools, answer, finish }: Session): Beat[] {
  const lines = (at: 'tool' | 'apply', tool: Tool, index: number): Beat[] =>
    [...tool.log.keys(), tool.log.length].map((line) => ({ at, tool: index, line, ms: line === 0 ? 450 : line === tool.log.length ? 750 : 480 }));
  return [
    { at: 'type', ms: prompt.length * 38 + 500 },
    { at: 'send', ms: 260 },
    { at: 'think', ms: readingTime(thought) + 900 },
    ...tools.flatMap((tool, i) => lines('tool', tool, i)),
    { at: 'answer', ms: readingTime(answer) + 500 },
    { at: 'ask', ms: 900 },
    { at: 'reach', ms: 1350 },
    { at: 'press', ms: 260 },
    { at: 'approved', ms: 800 },
    ...lines('apply', applied, 0),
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
        An example conversation. You ask why an app keeps restarting. The agent reads its status, metrics and logs with
        Hoplet’s tools, then plans a higher memory limit. It waits for you to approve the plan before applying it.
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
                <motion.p key="done" initial={{ opacity: 0 }} animate={{ opacity: 1 }}>Thought for 2 seconds</motion.p>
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
        {reached('ask') && (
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
        {reached('apply') && (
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

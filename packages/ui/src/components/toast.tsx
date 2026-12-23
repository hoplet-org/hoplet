"use client";

import {
  CircleCheck,
  CircleX,
  Info,
  LoaderCircle,
  TriangleAlert,
  X,
  type LucideIcon,
} from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { Toaster as Sonner, toast as sonner, type ToasterProps as SonnerProps } from "sonner";
import { Button } from "./button";
import { useShape } from "../lib/shape-context";
import { cn } from "../lib/utils";

type ToastKind = "message" | "success" | "error" | "info" | "warning" | "loading";

export interface ToastOptions {
  /** Reusing an id updates that toast in place and restarts its timer. */
  id?: string | number;
  description?: ReactNode;
  /** Milliseconds. `Infinity` keeps it until dismissed. */
  duration?: number;
  action?: {
    label: ReactNode;
    /** Call `event.preventDefault()` to keep the toast open. */
    onClick: (event: MouseEvent<HTMLButtonElement>) => void;
  };
}

const DURATION = 4000;
const ERROR_DURATION = 7000;

const KINDS: Record<ToastKind, { icon: LucideIcon; label: string; className: string }> = {
  message: { icon: Info, label: "Notice", className: "text-muted-foreground" },
  info: { icon: Info, label: "Info", className: "text-muted-foreground" },
  success: { icon: CircleCheck, label: "Success", className: "text-ok-text" },
  error: { icon: CircleX, label: "Error", className: "text-fail-text" },
  warning: { icon: TriangleAlert, label: "Warning", className: "text-warn-text" },
  loading: {
    icon: LoaderCircle,
    label: "Loading",
    className: "animate-spin text-muted-foreground motion-reduce:animate-none",
  },
};

/** Pointer interaction or a hidden document: sonner pauses every timer. */
const HaltedContext = createContext(false);

let revision = 0;

function show(kind: ToastKind, message: ReactNode, options: ToastOptions = {}) {
  const requested = options.duration;
  const base =
    kind === "loading"
      ? Infinity
      : requested && requested > 0
        ? requested
        : kind === "error"
          ? ERROR_DURATION
          : DURATION;
  revision += 1;
  // Sonner restores a toast's full time on update only when its duration
  // changes, so every call gets a sub-millisecond-different one. That keeps
  // the fuse, which restarts per call, true to the timer.
  const duration = base + (revision % 1000) / 1000;
  const call = revision;
  return sonner.custom(
    (id) => (
      <ToastCard
        id={id}
        kind={kind}
        title={message}
        options={options}
        duration={duration}
        revision={call}
      />
    ),
    { id: options.id, duration },
  );
}

export const toast = Object.assign(
  (message: ReactNode, options?: ToastOptions) => show("message", message, options),
  {
    message: (message: ReactNode, options?: ToastOptions) => show("message", message, options),
    success: (message: ReactNode, options?: ToastOptions) => show("success", message, options),
    error: (message: ReactNode, options?: ToastOptions) => show("error", message, options),
    info: (message: ReactNode, options?: ToastOptions) => show("info", message, options),
    warning: (message: ReactNode, options?: ToastOptions) => show("warning", message, options),
    loading: (message: ReactNode, options?: ToastOptions) => show("loading", message, options),
    dismiss: (id?: string | number) => sonner.dismiss(id),
  },
);

interface ToastCardProps {
  id: string | number;
  kind: ToastKind;
  title: ReactNode;
  options: ToastOptions;
  duration: number;
  revision: number;
}

function ToastCard({ id, kind, title, options, duration, revision }: ToastCardProps) {
  const shape = useShape();
  const { icon: Icon, label, className } = KINDS[kind];
  const { description, action } = options;

  return (
    <div
      className={cn(
        "relative flex h-full w-full items-start gap-2.5 overflow-hidden border border-border bg-popover p-3 text-popover-foreground shadow-surface-4",
        // Sonner only hides the content of toasts stacked behind when it styles them.
        "*:transition-opacity group-data-[expanded=false]/toast:group-data-[front=false]/toast:*:opacity-0",
        shape.container,
      )}
    >
      <Icon role="img" aria-label={label} className={cn("mt-0.5 size-4 shrink-0", className)} />
      <div className="min-w-0 flex-1 [overflow-wrap:anywhere]">
        <div className="text-body font-medium">{title}</div>
        {description ? (
          <div className="mt-0.5 max-h-40 overflow-y-auto text-caption text-muted-foreground">
            {description}
          </div>
        ) : null}
        {action ? (
          <Button
            type="button"
            variant="secondary"
            size="compact"
            className="mt-2 max-w-full [&_*]:pointer-events-none"
            onClick={(event) => {
              action.onClick(event);
              if (!event.defaultPrevented) sonner.dismiss(id);
            }}
          >
            <span className="block truncate">{action.label}</span>
          </Button>
        ) : null}
      </div>
      {kind !== "loading" && (
        <Button
          type="button"
          variant="ghost"
          size="icon-compact"
          className="-my-1 -mr-1 shrink-0 [&_*]:pointer-events-none"
          aria-label="Close toast"
          onClick={() => sonner.dismiss(id)}
        >
          <X />
        </Button>
      )}
      {Number.isFinite(duration) && <Fuse key={revision} duration={duration} />}
    </div>
  );
}

/** The time left, paused under the same conditions as sonner's timer. */
function Fuse({ duration }: { duration: number }) {
  const halted = useContext(HaltedContext);
  const ref = useRef<HTMLSpanElement>(null);
  const animation = useRef<Animation | null>(null);
  const [expanded, setExpanded] = useState(false);

  useEffect(() => {
    const node = ref.current;
    const item = node?.closest("[data-sonner-toast]");
    if (!node || !item) return;
    const read = () => setExpanded(item.getAttribute("data-expanded") === "true");
    read();
    const observer = new MutationObserver(read);
    observer.observe(item, { attributes: true, attributeFilter: ["data-expanded"] });
    animation.current = node.animate?.(
      [{ transform: "scaleX(1)" }, { transform: "scaleX(0)" }],
      { duration, fill: "forwards" },
    ) ?? null;
    return () => {
      observer.disconnect();
      animation.current?.cancel();
    };
  }, [duration]);

  useEffect(() => {
    if (halted || expanded) animation.current?.pause();
    else if (animation.current?.playState === "paused") animation.current.play();
  }, [halted, expanded, duration]);

  return (
    <span
      ref={ref}
      aria-hidden
      className="pointer-events-none absolute inset-x-0 bottom-0 h-0.5 origin-left bg-muted-foreground/50 motion-reduce:hidden"
    />
  );
}

export interface ToasterProps {
  position?: SonnerProps["position"];
}

export function Toaster({ position = "bottom-right" }: ToasterProps) {
  const [interacting, setInteracting] = useState(false);
  const [hidden, setHidden] = useState(() => typeof document !== "undefined" && document.hidden);

  useEffect(() => {
    const track = (event: Event) => {
      if (event.target instanceof Element && event.target.closest("[data-sonner-toaster]")) {
        setInteracting(event.type === "pointerdown");
      }
    };
    const visibility = () => setHidden(document.hidden);
    document.addEventListener("pointerdown", track, true);
    document.addEventListener("pointerup", track, true);
    document.addEventListener("visibilitychange", visibility);
    return () => {
      document.removeEventListener("pointerdown", track, true);
      document.removeEventListener("pointerup", track, true);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, []);

  return (
    <HaltedContext.Provider value={interacting || hidden}>
      <Sonner
        position={position}
        gap={8}
        toastOptions={{
          // `!` beats sonner's unlayered styles.
          className:
            "group/toast w-(--width) font-sans! rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)] focus-visible:shadow-none!",
        }}
      />
    </HaltedContext.Provider>
  );
}

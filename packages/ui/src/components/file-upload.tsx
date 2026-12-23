"use client";

import { CircleAlert, CircleCheck, FileText, Loader2, Upload, X } from "lucide-react";
import { motion } from "motion/react";
import { useId, useRef, useState, type DragEvent } from "react";
import { cn } from "../lib/utils";
import { useShape } from "../lib/shape-context";
import { spring } from "../lib/springs";
import { Button } from "./button";

export interface FileUploadProps {
  /** Handles one chosen file. Reject to show the error. Omit with `onBrowse`. */
  onFile?: (file: File) => void | Promise<void>;
  /** Same syntax as the input attribute; dropped files are checked too. */
  accept?: string;
  /** Replaces the browser picker (desktop native dialog). */
  onBrowse?: () => void;
  label: string;
  hint?: string;
  error?: string | null;
  busy?: boolean;
  disabled?: boolean;
  /** Single-row version. */
  compact?: boolean;
  /** Name of a file chosen outside the component. */
  fileName?: string | null;
  onClear?: () => void;
  /** Mark the row done when `onFile` settles. Turn off if success is reported elsewhere. */
  showSuccess?: boolean;
  className?: string;
}

interface Picked {
  name: string;
  size: number;
  status: "busy" | "done" | "error";
  message?: string;
}

const MIME_BY_EXTENSION: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  gif: "image/gif",
  txt: "text/plain",
};

const TYPE_LABEL: Record<string, string> = {
  "image/png": "PNG",
  "image/jpeg": "JPEG",
  "image/webp": "WebP",
  "image/gif": "GIF",
  "image/*": "an image",
  "text/plain": "plain text",
};

function parseAccept(accept?: string): string[] {
  return (accept ?? "")
    .split(",")
    .map((t) => t.trim().toLowerCase())
    .filter(Boolean);
}

function accepts(file: File, tokens: string[]): boolean {
  if (tokens.length === 0) return true;
  const name = file.name.toLowerCase();
  const type = file.type.toLowerCase() || MIME_BY_EXTENSION[name.split(".").pop() ?? ""] || "";
  return tokens.some((token) => {
    if (token.startsWith(".")) {
      // `.env.*` is a glob; a plain `.ext` is a suffix.
      const pattern = token.replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*");
      return new RegExp(`${pattern}$`).test(name);
    }
    if (token.endsWith("/*")) return type.startsWith(token.slice(0, -1));
    return type === token;
  });
}

function describeAccept(tokens: string[]): string {
  const names = tokens.map((t) => TYPE_LABEL[t] ?? t);
  const last = names.pop();
  return names.length ? `${names.join(", ")} or ${last}` : (last ?? "");
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function FileUpload({
  onFile,
  accept,
  onBrowse,
  label,
  hint,
  error,
  busy = false,
  disabled = false,
  compact = false,
  fileName,
  onClear,
  showSuccess = true,
  className,
}: FileUploadProps) {
  const shape = useShape();
  const hintId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const dragDepth = useRef(0);
  const run = useRef(0);
  const [over, setOver] = useState(false);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [rejection, setRejection] = useState<string | null>(null);

  const working = busy || picked?.status === "busy";
  const locked = working || disabled;
  const droppable = !!onFile && !locked;

  const rowName = fileName ?? picked?.name ?? null;
  const size = picked && picked.name === rowName ? picked.size : null;
  const problem = rejection ?? picked?.message ?? error ?? null;
  const status = working ? "busy" : problem ? "error" : showSuccess || fileName ? "done" : "idle";

  async function take(files: FileList | null) {
    if (!files?.length || !onFile || locked) return;
    if (files.length > 1) {
      setRejection("Choose one file at a time.");
      return;
    }
    const file = files[0]!;
    const tokens = parseAccept(accept);
    if (!accepts(file, tokens)) {
      setRejection(`${file.name} is not accepted. Use ${describeAccept(tokens)}.`);
      return;
    }
    setRejection(null);
    const id = ++run.current;
    const row = { name: file.name, size: file.size };
    setPicked({ ...row, status: "busy" });
    try {
      await onFile(file);
      if (run.current === id) setPicked({ ...row, status: "done" });
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      if (run.current === id) setPicked({ ...row, status: "error", message: message || "Could not use that file." });
    }
  }

  function clear() {
    run.current++;
    setPicked(null);
    setRejection(null);
    onClear?.();
  }

  function endDrag() {
    dragDepth.current = 0;
    setOver(false);
  }

  // Every drag is cancelled, even when not droppable, so the webview never
  // navigates to a file released on the zone.
  const dragHandlers = {
    onDragEnter(e: DragEvent) {
      e.preventDefault();
      dragDepth.current++;
      if (droppable) setOver(true);
    },
    onDragOver(e: DragEvent) {
      e.preventDefault();
      e.dataTransfer.dropEffect = droppable ? "copy" : "none";
    },
    onDragLeave() {
      dragDepth.current = Math.max(0, dragDepth.current - 1);
      if (dragDepth.current === 0) setOver(false);
    },
    onDrop(e: DragEvent) {
      e.preventDefault();
      endDrag();
      if (droppable) void take(e.dataTransfer.files);
    },
  };

  const browse = (
    <Button
      type="button"
      variant="secondary"
      size="compact"
      disabled={locked}
      aria-describedby={hint ? hintId : undefined}
      onClick={() => (onBrowse ? onBrowse() : inputRef.current?.click())}
    >
      Browse
    </Button>
  );

  const icon = (
    <motion.span
      aria-hidden
      animate={over ? { y: -3, scale: 1.08 } : { y: 0, scale: 1 }}
      transition={spring.moderate}
      className={cn(
        "grid shrink-0 place-items-center border border-border/70 bg-card",
        compact ? "size-7" : "size-9",
        over ? "text-foreground" : "text-muted-foreground",
        shape.item,
      )}
    >
      <Upload className="size-4" />
    </motion.span>
  );

  const zoneClass = cn(
    "border border-dashed transition-colors",
    shape.container,
    over && droppable ? "border-primary bg-primary/5" : "border-border bg-surface/50",
    disabled && "opacity-50",
  );

  const row = rowName ? (
    <div className="flex min-w-0 items-center gap-2.5">
      {status === "busy" ? (
        <Loader2 aria-label="Working" className="size-4 shrink-0 animate-spin text-muted-foreground motion-reduce:animate-none" />
      ) : status === "error" ? (
        <CircleAlert aria-label="Failed" className="size-4 shrink-0 text-fail-text" />
      ) : status === "done" ? (
        <CircleCheck aria-label="Done" className="size-4 shrink-0 text-ok-text" />
      ) : (
        <FileText aria-hidden className="size-4 shrink-0 text-muted-foreground" />
      )}
      <span title={rowName} className="min-w-0 flex-1 truncate text-caption text-foreground">
        {rowName}
      </span>
      {size === null ? null : (
        <span className="shrink-0 text-caption tabular-nums text-muted-foreground">{formatSize(size)}</span>
      )}
      <Button type="button" variant="ghost" size="icon-compact" aria-label={`Clear ${rowName}`} disabled={locked} onClick={clear}>
        <X />
      </Button>
    </div>
  ) : null;

  return (
    <div className={cn("space-y-2", className)} {...dragHandlers} onDragEnd={endDrag}>
      {onFile && !onBrowse ? (
        <input
          ref={inputRef}
          type="file"
          accept={accept}
          aria-label={label}
          tabIndex={-1}
          className="hidden"
          onChange={(e) => {
            void take(e.target.files);
            // Lets the same file be picked again.
            e.target.value = "";
          }}
        />
      ) : null}

      {compact ? (
        <div className={cn(zoneClass, "px-2.5 py-1.5")}>
          {row ?? (
            <div className="flex min-w-0 items-center gap-2.5">
              {working ? (
                <Loader2 aria-label="Working" className="size-4 shrink-0 animate-spin text-muted-foreground motion-reduce:animate-none" />
              ) : (
                icon
              )}
              <div className="min-w-0 flex-1">
                <p className="truncate text-body text-foreground">{label}</p>
                {hint ? (
                  <p id={hintId} className="truncate text-caption text-muted-foreground">
                    {hint}
                  </p>
                ) : null}
              </div>
              {browse}
            </div>
          )}
        </div>
      ) : (
        <>
          <div className={cn(zoneClass, "flex flex-col items-center gap-2 px-4 py-5 text-center")}>
            {icon}
            <p className="text-body font-medium text-foreground">{label}</p>
            {hint ? (
              <p id={hintId} className="text-caption text-muted-foreground">
                {hint}
              </p>
            ) : null}
            {browse}
          </div>
          {row ? <div className={cn("border border-border/80 bg-surface/50 py-1 pl-3 pr-1.5", shape.input)}>{row}</div> : null}
        </>
      )}

      {problem ? (
        <p role="alert" className="text-caption text-fail-text">
          {problem}
        </p>
      ) : null}
    </div>
  );
}

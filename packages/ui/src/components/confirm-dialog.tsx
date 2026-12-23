"use client";

import { AlertTriangle, Trash2, type LucideIcon } from "lucide-react";
import { useEffect, useId, useState, type ReactNode } from "react";
import { Button } from "./button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "./dialog";
import { HoldButton } from "./hold-button";
import { Input } from "./input";
import { cn } from "../lib/utils";

export interface ConfirmDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description: ReactNode;
  /** Optional target identifier highlighted in a mono pill (e.g. app/db/server name). */
  target?: string;
  /** When true and `target` is set, requires the user to type `target` to unlock confirmation. */
  requireTypedTarget?: boolean;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: "danger" | "warning";
  /** Overrides the tone's icon. */
  icon?: LucideIcon;
  /** Extra fields or notes shown between the description and the actions. */
  children?: ReactNode;
  /** Blocks confirming until the caller's own fields in `children` are valid. */
  confirmDisabled?: boolean;
  /**
   * Runs once the hold completes. Return the promise: the dialog stays busy
   * until it settles, closes on success, and on rejection stays open and shows
   * the error. Do not close the dialog or toast the error yourself.
   */
  onConfirm: () => void | Promise<void>;
}

/**
 * The one way to confirm a consequential action. The confirm control is always
 * press-and-hold, so no confirmation in either app can be clicked through.
 */
export function ConfirmDialog(props: ConfirmDialogProps) {
  const { open, onOpenChange, onConfirm } = props;
  // Callers usually clear the item being confirmed to close the dialog. Keep
  // showing what was there, so the text does not blank out during the exit.
  const [lastOpen, setLastOpen] = useState(props);
  if (open && lastOpen !== props) setLastOpen(props);
  const {
    title,
    description,
    target,
    requireTypedTarget = false,
    confirmLabel = "Confirm",
    cancelLabel = "Cancel",
    tone = "danger",
    icon,
    children,
    confirmDisabled = false,
  } = open ? props : lastOpen;

  const [busy, setBusy] = useState(false);
  const [typed, setTyped] = useState("");
  const [error, setError] = useState<string | null>(null);
  const typedId = useId();

  useEffect(() => {
    if (open) return;
    setTyped("");
    setError(null);
  }, [open, props.target]);

  const needsTyped = Boolean(requireTypedTarget && target);
  const canConfirm = !confirmDisabled && (!needsTyped || typed.trim() === target);

  async function handleConfirm() {
    if (!open || !canConfirm || busy) return;
    setBusy(true);
    setError(null);
    try {
      await onConfirm();
      onOpenChange(false);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  }

  const isDanger = tone === "danger";
  const Icon = icon ?? (isDanger ? Trash2 : AlertTriangle);

  return (
    <Dialog
      open={open}
      role="alertdialog"
      dismissible={!busy}
      onOpenChange={(next) => {
        if (!busy) onOpenChange(next);
      }}
    >
      <DialogContent size="sm" className="p-6">
        <div className="flex items-start gap-3.5">
          <div
            className={cn(
              "mt-0.5 flex size-9 shrink-0 items-center justify-center rounded-lg",
              isDanger
                ? "bg-destructive-light text-fail-text"
                : "bg-warn/15 text-warn-text",
            )}
          >
            <Icon className="size-4" strokeWidth={1.75} aria-hidden />
          </div>
          <DialogHeader className="mb-0 min-w-0 flex-1">
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription className="mt-1 leading-relaxed">
              {description}
            </DialogDescription>
          </DialogHeader>
        </div>

        {target && !needsTyped ? (
          <div className="mt-4 rounded-lg border border-border/80 bg-surface px-3.5 py-2 font-mono text-body font-medium text-foreground">
            {target}
          </div>
        ) : null}

        {needsTyped && target ? (
          <div className="mt-4 space-y-1.5">
            <label
              htmlFor={typedId}
              className="block text-caption font-medium text-foreground"
            >
              Type <code className="font-mono font-medium text-foreground">{target}</code> to confirm
            </label>
            <Input
              id={typedId}
              type="text"
              value={typed}
              onChange={(e) => setTyped(e.target.value)}
              placeholder={target}
              autoComplete="off"
              spellCheck={false}
              className="font-mono"
            />
          </div>
        ) : null}

        {children ? <div className="mt-4">{children}</div> : null}

        {error ? (
          <div
            role="alert"
            className="mt-4 rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-body text-fail-text"
          >
            {error}
          </div>
        ) : null}

        <DialogFooter className="mt-6">
          <Button
            type="button"
            variant="ghost"
            disabled={busy}
            onClick={() => onOpenChange(false)}
          >
            {cancelLabel}
          </Button>
          <HoldButton
            tone={tone}
            loading={busy}
            disabled={!canConfirm}
            onHold={() => void handleConfirm()}
          >
            {confirmLabel}
          </HoldButton>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

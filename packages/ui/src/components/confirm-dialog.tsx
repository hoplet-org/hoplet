"use client";

import { AlertTriangle, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { Button } from "./button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "./dialog";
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
  onConfirm: () => void | Promise<void>;
}

export function ConfirmDialog({
  open,
  onOpenChange,
  title,
  description,
  target,
  requireTypedTarget = false,
  confirmLabel = "Confirm",
  cancelLabel = "Cancel",
  tone = "danger",
  onConfirm,
}: ConfirmDialogProps) {
  const [busy, setBusy] = useState(false);
  const [typed, setTyped] = useState("");

  useEffect(() => {
    if (!open) setTyped("");
  }, [open, target]);

  const needsTyped = Boolean(requireTypedTarget && target);
  const canConfirm = !needsTyped || typed.trim() === target;

  async function handleConfirm() {
    if (!canConfirm) return;
    setBusy(true);
    try {
      await onConfirm();
      onOpenChange(false);
    } finally {
      setBusy(false);
    }
  }

  const isDanger = tone === "danger";

  return (
    <Dialog
      open={open}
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
            {isDanger ? (
              <Trash2 className="size-4" strokeWidth={1.75} />
            ) : (
              <AlertTriangle className="size-4" strokeWidth={1.75} />
            )}
          </div>
          <DialogHeader className="mb-0 min-w-0 flex-1">
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription className="mt-1 leading-relaxed">
              {description}
            </DialogDescription>
          </DialogHeader>
        </div>

        {target ? (
          <div className="mt-4 rounded-lg border border-border/80 bg-surface px-3.5 py-2 font-mono text-body font-medium text-foreground">
            {target}
          </div>
        ) : null}

        {needsTyped && target ? (
          <div className="mt-4 space-y-1.5">
            <label
              htmlFor="confirm-dialog-typed-target"
              className="block text-caption font-medium text-foreground"
            >
              Type <code className="font-mono font-medium text-foreground">{target}</code> to confirm
            </label>
            <Input
              id="confirm-dialog-typed-target"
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

        <DialogFooter className="mt-6">
          <Button
            type="button"
            variant="ghost"
            disabled={busy}
            onClick={() => onOpenChange(false)}
          >
            {cancelLabel}
          </Button>
          <Button
            type="button"
            variant={isDanger ? "destructive" : "primary"}
            loading={busy}
            disabled={!canConfirm}
            onClick={() => void handleConfirm()}
          >
            {confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

"use client";

import { Eye, EyeOff } from "lucide-react";
import { forwardRef, useState } from "react";
import { Input, type InputProps } from "./input";
import { nestedRadius, useShape } from "../lib/shape-context";
import { useSize } from "../lib/size-context";
import { cn } from "../lib/utils";

type PasswordInputProps = Omit<InputProps, "type">;

const PasswordInput = forwardRef<HTMLInputElement, PasswordInputProps>(
  ({ className, size, disabled, ...props }, ref) => {
    const [visible, setVisible] = useState(false);
    const shape = useShape();
    const sizeClasses = useSize(size);
    const compact = sizeClasses.variant === "compact";
    const inset = compact ? 2 : 4;
    const toggleRadius = nestedRadius(shape.bgRadius, inset);

    return (
      <span data-slot="password-input" className="relative block w-full min-w-0">
        <Input
          ref={ref}
          size={size}
          type={visible ? "text" : "password"}
          disabled={disabled}
          className={cn(compact ? "pr-8" : "pr-10", className)}
          {...props}
        />
        <button
          type="button"
          disabled={disabled}
          aria-label={visible ? "Hide password" : "Show password"}
          aria-pressed={visible}
          onClick={() => setVisible((v) => !v)}
          style={{ right: inset, borderRadius: toggleRadius }}
          className={cn(
            "absolute top-1/2 flex -translate-y-1/2 cursor-pointer items-center justify-center text-muted-foreground outline-none",
            "transition-colors duration-80 hover:bg-hover hover:text-foreground",
            "focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)] focus-visible:ring-offset-1 focus-visible:ring-offset-background",
            "disabled:pointer-events-none disabled:opacity-50",
            compact ? "size-6" : "size-7"
          )}
        >
          {visible ? (
            <EyeOff size={sizeClasses.icon} strokeWidth={1.75} aria-hidden />
          ) : (
            <Eye size={sizeClasses.icon} strokeWidth={1.75} aria-hidden />
          )}
        </button>
      </span>
    );
  }
);

PasswordInput.displayName = "PasswordInput";

export { PasswordInput };
export type { PasswordInputProps };
export default PasswordInput;

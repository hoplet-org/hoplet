"use client";

import { forwardRef, type HTMLAttributes } from "react";
import { cva, type VariantProps } from "class-variance-authority";
import type { IconComponent } from "../lib/icon-context";
import { cn } from "../lib/utils";
import { useShape } from "../lib/shape-context";
import { useSizeVariant } from "../lib/size-context";

// ---------------------------------------------------------------------------
// Badge is a short label for status, category or metadata, in 3 variants:
//   solid: a light tint of the color behind foreground text.
//   dot:   a neutral outline and foreground text; only the dot is colored.
//   ghost: the dot and its label alone, no outline and no side padding, in
//          the surrounding text color. For rows and tables, where the label
//          lines up with the column and lifts with the row.
// Each color is a single hex. The solid tint is mixed against the page
// background at render time, so the same hex works in light and dark themes.
// ---------------------------------------------------------------------------

// Semantic token mapping keeps badges aligned with Hoplet's warm-graphite palette
// across light and dark themes (no raw Tailwind hexes or violet/lavender hues).
// Legacy color keys remain typed and accepted for API compatibility.
const badgeColors = {
  accent: "var(--fluid-accent)",
  gray: "var(--idle)",
  red: "var(--fail)",
  orange: "var(--warn)",
  amber: "var(--warn)",
  yellow: "var(--warn)",
  lime: "var(--ok)",
  green: "var(--ok)",
  emerald: "var(--ok)",
  teal: "var(--chart-2)",
  cyan: "var(--chart-4)",
  blue: "var(--busy)",
  indigo: "var(--busy)",
  violet: "var(--chart-4)",
  purple: "var(--chart-2)",
  fuchsia: "oklch(0.56 0.16 345)",
  pink: "oklch(0.56 0.16 345)",
  rose: "var(--fail)",
} as const;

type BadgeColor = keyof typeof badgeColors;

const badgeVariants = cva(
  // Shrinks to its box (a narrow table cell) and ends its label in an
  // ellipsis rather than being cut at the edge.
  "inline-flex min-w-0 max-w-full items-center whitespace-nowrap",
  {
    variants: {
      variant: {
        solid: "",
        dot: "border border-border text-foreground",
        ghost: "",
      },
      // The two-step size ladder shared by every control: 24px tall by
      // default, 20px compact. The height is fixed rather than padded so the
      // trimmed label below can't shrink the badge.
      size: {
        default: "h-6 px-2.5 text-[length:var(--fs-caption,0.75rem)] leading-[var(--lh-caption,1rem)] gap-1.5",
        compact: "h-5 px-2 text-[length:var(--fs-caption-compact,0.6875rem)] leading-[var(--lh-caption-compact,0.875rem)] gap-1",
      },
    },
    // Ghost has nothing to pad away from, so its dot sits on the edge.
    compoundVariants: [{ variant: "ghost", className: "px-0" }],
    defaultVariants: {
      variant: "solid",
      size: "default",
    },
  }
);

type BadgeSizeCanonical = "default" | "compact";

/** Public size values: the canonical two-size scale plus the pre-sizes-system
 *  aliases, kept so existing call sites keep compiling. Aliases resolve onto
 *  the canonical ladder (sm → compact; md/lg → default). */
type BadgeSize = BadgeSizeCanonical | "sm" | "md" | "lg";

const legacySizeAliases: Partial<Record<BadgeSize, BadgeSizeCanonical>> = {
  sm: "compact",
  md: "default",
  lg: "default",
};

interface BadgeProps
  extends Omit<HTMLAttributes<HTMLSpanElement>, "color">,
    Omit<VariantProps<typeof badgeVariants>, "size"> {
  color?: BadgeColor;
  /** Optional leading icon aligned vertically with the label. */
  icon?: IconComponent;
  /** Omitted, the badge follows the surrounding SizeProvider. Legacy
   *  sm/md/lg values still resolve. */
  size?: BadgeSize;
}

const Badge = forwardRef<HTMLSpanElement, BadgeProps>(
  (
    {
      className,
      variant = "solid",
      size: sizeProp,
      color = "gray",
      icon: Icon,
      children,
      style,
      ...props
    },
    ref
  ) => {
    // Corner radius comes from the shape context (rounded, pill or sharp), so
    // badges follow the rest of the app instead of hard-coding a radius.
    const shape = useShape();
    // Resolve the size: explicit prop (legacy aliases mapped onto the
    // canonical ladder) > surrounding SizeProvider > default.
    const contextSize = useSizeVariant();
    const size: BadgeSizeCanonical = sizeProp
      ? legacySizeAliases[sizeProp] ?? (sizeProp as BadgeSizeCanonical)
      : contextSize === "compact"
        ? "compact"
        : "default";
    const colorValue = badgeColors[color];
    const isSolid = variant === "solid";
    const dotSize = size === "compact" ? 6 : 7;

    // 15% of the hue mixed into the page background: a tint that sits at the
    // right depth in either theme, under plain foreground text. Gray skips
    // the mix and takes the theme's neutral fill (`--accent`), so a gray
    // badge matches the other neutral fills around it.
    const colorStyle = isSolid
      ? color === "gray"
        ? { backgroundColor: "var(--accent)", color: "var(--foreground)" }
        : {
            color: "var(--foreground)",
            backgroundColor: `color-mix(in oklab, ${colorValue} 15%, var(--card))`,
          }
      : {};

    // The dot carries the full-strength hex. Gray uses the theme's muted text
    // color instead, so the neutral dot stays visible in both themes.
    const dotColor = color === "gray" ? "var(--muted-foreground)" : colorValue;

    return (
      <span
        ref={ref}
        className={cn(badgeVariants({ variant, size }), shape.item, className)}
        style={{ ...colorStyle, ...style }}
        {...props}
      >
        {!isSolid && (
          <span
            className="shrink-0 rounded-full"
            style={{
              width: dotSize,
              height: dotSize,
              backgroundColor: dotColor,
            }}
          />
        )}
        {Icon && (
          <Icon
            size={size === "compact" ? 11 : 12}
            strokeWidth={1.75}
            aria-hidden
            className="shrink-0"
          />
        )}
        <span className="min-w-0 truncate">{children}</span>
      </span>
    );
  }
);

Badge.displayName = "Badge";

export { Badge, badgeVariants, badgeColors };
export type { BadgeProps, BadgeColor, BadgeSize };

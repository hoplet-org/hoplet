type TypeScaleVariant = "default" | "compact";

/** One role at one ladder step, in px. */
interface TypeScalePair {
  size: number;
  leading: number;
}

/** One role's font size at each ladder step, in px. */
interface TypeScaleStep {
  default: number;
  compact: number;
}

const typeStyles = {
  /** Page titles. */
  display: {
    default: { size: 28, leading: 34 },
    compact: { size: 24, leading: 30 },
  },
  /** Page/section titles (20/28). */
  title: {
    default: { size: 20, leading: 28 },
    compact: { size: 17, leading: 24 },
  },
  /** Card/panel titles, emphasized rows (15/22). */
  subtitle: {
    default: { size: 15, leading: 22 },
    compact: { size: 14, leading: 20 },
  },
  /** Control labels, body copy, and paragraphs. 20px also puts a row of
   *  padded text on the 36px ladder (8 + 20 + 8), 18px on the 28px one. */
  body: {
    default: { size: 13, leading: 20 },
    compact: { size: 12, leading: 18 },
  },
  /** Secondary text: descriptions, meta rows, errors, group labels. */
  caption: {
    default: { size: 12, leading: 16 },
    compact: { size: 11, leading: 14 },
  },
  /** Keyboard caps, counters, tiny badges. Single line only. */
  micro: {
    default: { size: 11, leading: 14 },
    compact: { size: 10, leading: 12 },
  },
} as const satisfies Record<string, Record<TypeScaleVariant, TypeScalePair>>;

type TypeScaleRole = keyof typeof typeStyles;

const typeScaleRoles = Object.keys(typeStyles) as TypeScaleRole[];

/** Font sizes alone, per role and step: the shape `typeScale` has always
 *  had, for code that reads it as numbers. */
const typeScale = Object.fromEntries(
  typeScaleRoles.map((role) => [
    role,
    { default: typeStyles[role].default.size, compact: typeStyles[role].compact.size },
  ])
) as Record<TypeScaleRole, TypeScaleStep>;

// Class strings per role and step (size + leading). Arbitrary values over the CSS variables,
// with rem fallbacks so density scaling on root font-size scales consistently, and stock
// tailwind-merge reads them as font-size / line-height (a bare `text-caption`
// would be taken for a color and dropped next to `text-muted-foreground`).
const typeClasses = {
  default: {
    display: "text-[length:var(--fs-display,1.75rem)] leading-[var(--lh-display,2.125rem)]",
    title: "text-[length:var(--fs-title,1.25rem)] leading-[var(--lh-title,1.75rem)]",
    subtitle: "text-[length:var(--fs-subtitle,0.9375rem)] leading-[var(--lh-subtitle,1.375rem)]",
    body: "text-[length:var(--fs-body,0.8125rem)] leading-[var(--lh-body,1.25rem)]",
    caption: "text-[length:var(--fs-caption,0.75rem)] leading-[var(--lh-caption,1rem)]",
    micro: "text-[length:var(--fs-micro,0.6875rem)] leading-[var(--lh-micro,0.875rem)]",
  },
  compact: {
    display: "text-[length:var(--fs-display-compact,1.5rem)] leading-[var(--lh-display-compact,1.875rem)]",
    title: "text-[length:var(--fs-title-compact,1.0625rem)] leading-[var(--lh-title-compact,1.5rem)]",
    subtitle: "text-[length:var(--fs-subtitle-compact,0.875rem)] leading-[var(--lh-subtitle-compact,1.25rem)]",
    body: "text-[length:var(--fs-body-compact,0.75rem)] leading-[var(--lh-body-compact,1.125rem)]",
    caption: "text-[length:var(--fs-caption-compact,0.6875rem)] leading-[var(--lh-caption-compact,0.875rem)]",
    micro: "text-[length:var(--fs-micro-compact,0.625rem)] leading-[var(--lh-micro-compact,0.75rem)]",
  },
} as const satisfies Record<TypeScaleVariant, Record<TypeScaleRole, string>>;

/** The class string for one role at one step (size + leading). */
function typeClass(role: TypeScaleRole, variant: TypeScaleVariant = "default"): string {
  return typeClasses[variant][role];
}

/** Editable fields add this after their role. iOS Safari zooms the page into
 *  a focused field set under 16px, so touch screens get 16px. It sets the
 *  size only: the role's leading and the field's fixed height stay, and
 *  desktop keeps the role. `useSize().field` is body plus this. */
const fieldTouchClass = "pointer-coarse:text-[16px]";

export { typeStyles, typeScale, typeScaleRoles, typeClasses, typeClass, fieldTouchClass };
export type { TypeScaleRole, TypeScaleVariant, TypeScalePair, TypeScaleStep };

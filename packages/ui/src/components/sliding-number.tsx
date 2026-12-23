"use client";

import { cn } from "../lib/utils";

interface SlidingNumberProps {
  value: number;
  /** Returns the display string. Only the characters 0-9 roll. */
  format?: (n: number) => string;
  className?: string;
}

const DIGITS = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];

// Glyphs are drawn from data-d by a pseudo-element, so they can never be copied.
const GLYPH = "before:content-[attr(data-d)]";

/** A number whose digits roll vertically when it changes. */
export function SlidingNumber({ value, format = String, className }: SlidingNumberProps) {
  const text = format(value);
  if (!Number.isFinite(value)) return <span className={cn("tabular-nums", className)}>{text}</span>;

  // Keys count from the end of the integer part, so a digit keeps its column
  // when the number grows a place or the unit changes.
  const integer = /\d[\d,]*/.exec(text);
  const anchor = integer ? integer.index + integer[0].length : text.length;

  return (
    <span className={cn("tabular-nums", className)}>
      <span className="sr-only">{text}</span>
      <span aria-hidden="true" className="select-none whitespace-pre">
        {Array.from(text, (char, i) =>
          char >= "0" && char <= "9" ? (
            <span key={i - anchor} className="relative inline-block">
              {/* In flow: gives the column its width and text baseline. */}
              <span data-d={char} className={cn("invisible", GLYPH)} />
              <span className="absolute inset-0 overflow-hidden">
                <span
                  className="flex h-full flex-col transition-transform duration-200 ease-out motion-reduce:transition-none"
                  style={{ transform: `translateY(${-Number(char) * 100}%)` }}
                >
                  {DIGITS.map((d) => (
                    <span key={d} data-d={d} className={cn("block h-full shrink-0 text-center", GLYPH)} />
                  ))}
                </span>
              </span>
            </span>
          ) : (
            // Tabular figures also widen punctuation in this typeface.
            <span key={`${i - anchor}${char}`} className="normal-nums">{char}</span>
          ),
        )}
      </span>
    </span>
  );
}

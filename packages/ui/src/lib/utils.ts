import { createCn } from "cn/config";

/**
 * Registers the theme's type scale as font sizes. Without this the merger reads
 * `text-body` as a text colour, and pairing it with `text-foreground` silently
 * drops one of the two.
 */
export const cn = createCn({
  extend: {
    classGroups: {
      "font-size": [{ text: ["display", "title", "subtitle", "body", "caption", "micro"] }],
    },
  },
});

'use client';
// Arrow from Magic UI's Pointer: https://magicui.design/docs/components/pointer

import { motion } from 'motion/react';

/** A cursor that glides to the middle of its positioned parent, then presses. */
export function DemoPointer({ pressed }: { pressed: boolean }) {
  return (
    <motion.span
      className="pointer-events-none absolute top-1/2 left-1/2 z-20"
      initial={{ x: 230, y: 70, opacity: 0 }}
      animate={{ x: 0, y: 0, opacity: 1, scale: pressed ? 0.8 : 1 }}
      exit={{ opacity: 0, x: 26, y: 34, transition: { duration: 0.4 } }}
      transition={{ x: { duration: 1, ease: [0.3, 0, 0.1, 1] }, y: { duration: 1, ease: [0.5, 0, 0.2, 1] }, opacity: { duration: 0.3 }, scale: { duration: 0.12 } }}
    >
      <svg viewBox="0 0 16 16" width="28" height="28" stroke="#fff" fill="#000" strokeWidth="1" className="rotate-[-70deg] drop-shadow-[0_3px_6px_#0006]">
        <path d="M14.082 2.182a.5.5 0 0 1 .103.557L8.528 15.467a.5.5 0 0 1-.917-.007L5.57 10.694.803 8.652a.5.5 0 0 1-.006-.916l12.728-5.657a.5.5 0 0 1 .556.103z" />
      </svg>
    </motion.span>
  );
}

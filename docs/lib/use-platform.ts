'use client';

import { useEffect, useState } from 'react';
import { detectPlatform, macArchFromGpu, type PlatformInfo } from '@/lib/downloads';

interface UaHints {
  architecture?: string;
  platform?: string;
}

interface NavigatorWithUaData extends Navigator {
  userAgentData?: {
    platform?: string;
    getHighEntropyValues?: (hints: string[]) => Promise<UaHints>;
  };
}

function gpuRenderer(): string {
  try {
    const gl = document.createElement('canvas').getContext('webgl');
    if (!gl) return '';
    const info = gl.getExtension('WEBGL_debug_renderer_info');
    const renderer = String(gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER) ?? '');
    gl.getExtension('WEBGL_lose_context')?.loseContext();
    return renderer;
  } catch {
    return '';
  }
}

/** The visitor's OS and chip. Null until the browser has been asked. */
export function usePlatform(): PlatformInfo | null {
  const [platform, setPlatform] = useState<PlatformInfo | null>(null);

  useEffect(() => {
    let active = true;
    const nav = navigator as NavigatorWithUaData;
    const ua = nav.userAgent ?? '';
    const base = nav.userAgentData?.platform;

    const settle = (info: PlatformInfo) => {
      if (!active) return;
      if (info.os === 'macos') {
        // iPads ask for desktop pages with a Mac user agent. No Mac has a touchscreen.
        if (nav.maxTouchPoints > 1) info = { os: 'other', arch: 'unknown' };
        else if (info.arch === 'unknown') info = { os: 'macos', arch: macArchFromGpu(gpuRenderer()) };
      }
      setPlatform(info);
    };

    if (nav.userAgentData?.getHighEntropyValues) {
      nav.userAgentData
        .getHighEntropyValues(['architecture', 'platform'])
        .then((hints) => settle(detectPlatform(ua, hints.platform ?? base, hints.architecture)))
        // Some browsers block these hints.
        .catch(() => settle(detectPlatform(ua, base)));
    } else {
      settle(detectPlatform(ua, base));
    }
    return () => {
      active = false;
    };
  }, []);

  return platform;
}

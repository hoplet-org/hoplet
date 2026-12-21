'use client';

import { useState } from 'react';
import { CopyCommand } from '@/components/site/copy-command';
import { cn } from '@/lib/cn';

const inlineCodeCls = 'font-mono text-[0.9em] text-porcelain whitespace-nowrap';

export function ServerInstallCommands({
  cloneAndPackageCommand,
  uploadBundleCommand,
  serverInstallCommand,
}: {
  cloneAndPackageCommand: string;
  uploadBundleCommand: string;
  serverInstallCommand: string;
}) {
  const [engine, setEngine] = useState<'docker' | 'podman'>('docker');
  const buildCommand =
    engine === 'podman'
      ? cloneAndPackageCommand.replace('scripts/package.sh', 'ENGINE=podman scripts/package.sh')
      : cloneAndPackageCommand;

  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-[14px] text-mist-300">
          Build engine on your laptop:
        </p>
        <div
          role="group"
          aria-label="Build container engine"
          className="inline-flex rounded-lg border border-basalt-700 bg-basalt-950 p-0.5"
        >
          {(['docker', 'podman'] as const).map((item) => {
            const active = engine === item;
            return (
              <button
                key={item}
                type="button"
                aria-pressed={active}
                onClick={() => setEngine(item)}
                className={cn(
                  'min-h-8 rounded-md px-3 text-[12.5px] font-medium transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft',
                  active
                    ? 'bg-basalt-800 text-porcelain'
                    : 'text-mist-400 hover:text-porcelain',
                )}
              >
                {item === 'docker' ? 'Docker' : 'Podman'}
              </button>
            );
          })}
        </div>
      </div>

      <ol className="flex min-w-0 flex-col gap-3">
        <li>
          <CopyCommand
            context="1. Build on your laptop"
            command={buildCommand}
            label="Copy build command"
          />
        </li>
        <li>
          <CopyCommand
            context="2. Upload from your laptop"
            command={uploadBundleCommand}
            label="Copy upload command"
          />
        </li>
        <li className="flex min-w-0 flex-col gap-2">
          <p className="text-[13.5px] leading-relaxed text-mist-400">
            Connect with <code className={inlineCodeCls}>ssh you@your-server</code>, then run on the server:
          </p>
          <CopyCommand
            context="3. Install over SSH"
            command={serverInstallCommand}
            label="Copy server install command"
          />
        </li>
      </ol>
    </div>
  );
}

'use client';

import { useState } from 'react';
import { CopyCommand } from '@/components/site/copy-command';
import { cn } from '@/lib/cn';

const inlineCodeCls = 'font-mono text-[0.9em] text-paper whitespace-nowrap';

export function ServerInstallCommands({
  cloneAndPackageCommand,
  uploadBundleCommand,
  serverInstallCommand,
  buildArch = 'x64',
}: {
  cloneAndPackageCommand: string;
  uploadBundleCommand: string;
  serverInstallCommand: string;
  /** CPU of the computer that runs the build. The bundle is named after it. */
  buildArch?: 'x64' | 'arm64';
}) {
  const [engine, setEngine] = useState<'docker' | 'podman'>('docker');
  const buildCommand =
    engine === 'podman'
      ? cloneAndPackageCommand.replace('scripts/package.sh', 'ENGINE=podman scripts/package.sh')
      : cloneAndPackageCommand;

  const forArch = (command: string) =>
    buildArch === 'arm64' ? command.replaceAll('x86_64', 'aarch64') : command;

  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-[14px] text-ash-300">
          Build engine on your laptop:
        </p>
        <div
          role="group"
          aria-label="Build container engine"
          className="inline-flex rounded-lg border border-ink-700 bg-ink-950 p-0.5"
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
                  'min-h-8 rounded-md px-3 text-[12.5px] font-medium transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper',
                  active
                    ? 'bg-ink-800 text-paper'
                    : 'text-ash-400 hover:text-paper',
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
            command={forArch(uploadBundleCommand)}
            label="Copy upload command"
          />
        </li>
        <li className="flex min-w-0 flex-col gap-2">
          <p className="text-[13.5px] leading-relaxed text-ash-400">
            Connect with <code className={inlineCodeCls}>ssh you@your-server</code>, then run on the server:
          </p>
          <CopyCommand
            context="3. Install over SSH"
            command={forArch(serverInstallCommand)}
            label="Copy server install command"
          />
        </li>
      </ol>
    </div>
  );
}

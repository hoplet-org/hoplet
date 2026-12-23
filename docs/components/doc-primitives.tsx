import type { ReactNode } from 'react';

export function RoleBadge({
  role,
}: {
  role: 'Viewer' | 'Developer' | 'Admin' | 'Owner' | 'Public' | 'Session Only';
}) {
  const styles: Record<string, string> = {
    Viewer: 'border-border bg-muted text-muted-foreground',
    Developer: 'border-border bg-muted text-foreground',
    Admin: 'border-border bg-muted text-foreground',
    Owner: 'border-border bg-muted text-foreground',
    Public: 'border-border bg-muted text-foreground',
    'Session Only':
      'border-border bg-muted text-foreground',
  };
  return (
    <span
      className={`inline-flex items-center rounded-md border px-2 py-0.5 font-mono text-[11px] font-medium leading-4 ${
        styles[role] ?? styles.Viewer
      }`}
    >
      {role}
    </span>
  );
}

export function Endpoint({
  method,
  path,
  role,
  children,
}: {
  method: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE' | 'WS' | 'SSE';
  path: string;
  role?: 'Viewer' | 'Developer' | 'Admin' | 'Owner' | 'Public' | 'Session Only';
  children?: ReactNode;
}) {
  const methodColors: Record<string, string> = {
    GET: 'border-border bg-muted text-foreground',
    POST: 'border-border bg-muted text-foreground',
    PUT: 'border-border bg-muted text-foreground',
    PATCH: 'border-border bg-muted text-foreground',
    DELETE: 'border-destructive/40 text-destructive',
    WS: 'border-border bg-muted text-foreground',
    SSE: 'border-border bg-muted text-foreground',
  };
  return (
    <div className="not-prose my-4 overflow-hidden rounded-lg border border-border bg-card">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/80 bg-muted/50 px-3.5 py-2.5">
        <div className="flex items-center gap-2.5">
          <span
            className={`inline-flex items-center rounded border px-2 py-0.5 font-mono text-xs font-semibold tracking-wide ${
              methodColors[method] ?? methodColors.GET
            }`}
          >
            {method}
          </span>
          <code className="font-mono text-[13px] font-medium text-foreground">
            {path}
          </code>
        </div>
        {role && <RoleBadge role={role} />}
      </div>
      {children && (
        <div className="px-3.5 py-2.5 text-[13.5px] leading-relaxed text-muted-foreground">
          {children}
        </div>
      )}
    </div>
  );
}

export function StatGrid({
  items,
}: {
  items: { label: string; value: string; detail?: string }[];
}) {
  return (
    <div className="not-prose my-6 grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
      {items.map((item) => (
        <div
          key={item.label}
          className="flex h-full flex-col rounded-lg border border-border bg-card p-4"
        >
          <div className="font-sans text-[13px] font-medium text-muted-foreground">
            {item.label}
          </div>
          <div className="mt-1.5 font-sans text-lg font-semibold leading-snug tracking-tight text-foreground tabular-nums">
            {item.value}
          </div>
          {item.detail && (
            <div className="mt-1.5 text-xs leading-normal text-muted-foreground">
              {item.detail}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}

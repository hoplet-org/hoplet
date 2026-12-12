/**
 * The corner mark: the top-left corner of a frame with a square inside it.
 * Built on an 8-unit grid: stroke 1, gap 1, square 2, arm 8.
 */
export function RigMark({
  className = 'size-5',
  squareClassName = 'fill-current',
}: {
  className?: string;
  squareClassName?: string;
}) {
  return (
    <svg viewBox="0 0 8 8" aria-hidden="true" className={className} shapeRendering="crispEdges">
      <path d="M0 0H8V1H1V8H0Z" className="fill-current" />
      <rect x="2" y="2" width="2" height="2" className={squareClassName} />
    </svg>
  );
}

export function RigLogo({ className = 'size-5' }: { className?: string }) {
  return <RigMark className={className} squareClassName="fill-primary" />;
}

export function RigWordmark({ className = '' }: { className?: string }) {
  return (
    <span className={`inline-flex items-center gap-2 ${className}`}>
      <RigMark className="size-[1.05em]" squareClassName="fill-mulberry" />
      <span className="font-display text-[1.2em] leading-none font-semibold tracking-[-0.01em]">rig</span>
    </span>
  );
}

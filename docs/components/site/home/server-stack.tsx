const lid = 'M-190 -8 L-16 -100 Q0 -108 16 -100 L190 -8 Q205 0 190 8 L16 100 Q0 108 -16 100 L-190 8 Q-205 0 -190 -8Z';
const edge = 'M-197.5 0 Q-197.5 4 -190 8 L-16 100 Q0 108 16 100 L190 8 Q197.5 4 197.5 0';
const wall = edge + ' V42 Q197.5 46 190 50 L16 142 Q0 150 -16 142 L-190 50 Q-197.5 46 -197.5 42Z';

function Blade({ level }: { level: number }) {
  return (
    <g transform={`translate(0 ${level * 78})`}>
      <path d={wall} fill="url(#metal)" stroke="#696674" strokeWidth=".8" />
      <path d={lid} fill="url(#lid)" stroke="#9996a3" />
      <path d={lid} transform="scale(.94)" fill="none" stroke="#fff" opacity=".12" />
      <path d={edge} stroke="url(#rim)" strokeWidth="2" fill="none" />
      <path d={edge} transform="translate(0 38)" stroke="#000" strokeWidth="2" fill="none" />
      <g transform="matrix(1 .528 0 1 -174 18)">
        {Array.from({ length: 25 }, (_, i) => (
          <rect key={i} x={i * 4.1} width="2.5" height="18" rx="1" fill="#040405" stroke="#ffffff27" strokeWidth=".6" />
        ))}
        {[119, 130, 141].map(x => (
          <circle key={x} cx={x} cy="9" r="2.6" fill="#ffd0e2" />
        ))}
      </g>
      <g transform="matrix(1 -.528 0 1 26 114)">
        <rect width="143" height="6" rx="3" fill="#040306" stroke="#ffffff30" />
        <rect x="3" y="2" width="136" height="2" rx="1" fill="#c5d3de" />
      </g>
      {level === 0 ? (
        <g transform="matrix(1 .528 -1 .528 0 -52)">
          <path d="M0 0H96V12H12V96H0Z" fill="#fff" />
          <rect x="24" y="24" width="24" height="24" fill="#f476ac" />
        </g>
      ) : (
        <path d={lid} transform="scale(.91)" fill="url(#core)" stroke="#becad7" />
      )}
    </g>
  );
}

export function ServerStack() {
  return (
    <svg className="mx-auto w-full max-w-80" viewBox="-220 -125 440 450" aria-hidden="true" fill="none">
      <defs>
        <linearGradient id="metal">
          {['#111116','#34323b','#16151b','#28262f','#101015','#07070a','#26242c','#0c0b10'].map((color,i) =>
            <stop key={color} offset={[0,.025,.46,.49,.52,.78,.985,1][i]} stopColor={color} />)}
        </linearGradient>
        <linearGradient id="lid" x2=".68" y2="1">
          <stop stopColor="#53515f" /><stop offset=".42" stopColor="#25252e" /><stop offset="1" stopColor="#0d0c11" />
        </linearGradient>
        <linearGradient id="rim">
          <stop stopColor="#777583" /><stop offset=".48" stopColor="#eceaf4" /><stop offset="1" stopColor="#414049" />
        </linearGradient>
        <radialGradient id="core">
          <stop stopColor="#fff" /><stop offset=".79" stopColor="#9eabb9" /><stop offset="1" stopColor="#495364" />
        </radialGradient>
      </defs>
      {[2, 1, 0].map(level => <Blade key={level} level={level} />)}
    </svg>
  );
}

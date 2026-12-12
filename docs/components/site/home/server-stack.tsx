'use client';

import { useEffect, useState } from 'react';
import { Pause, Play } from 'lucide-react';

const lid = 'M-190 -8 L-16 -100 Q0 -108 16 -100 L190 -8 Q205 0 190 8 L16 100 Q0 108 -16 100 L-190 8 Q-205 0 -190 -8Z';
const edge = 'M-197.5 0 Q-197.5 4 -190 8 L-16 100 Q0 108 16 100 L190 8 Q197.5 4 197.5 0';
const wall = edge + ' V42 Q197.5 46 190 50 L16 142 Q0 150 -16 142 L-190 50 Q-197.5 46 -197.5 42Z';

function Blade({ level }: { level: number }) {
  return (
    <g transform={`translate(0 ${level * 78})`}>
      <g className={`blade blade-${level}`}>
        <path d={wall} fill="url(#metal)" stroke="#696674" strokeWidth=".8" />
        <path d={lid} fill="url(#lid)" stroke="#9996a3" />
        <path d={lid} transform="scale(.94)" fill="none" stroke="#fff" opacity=".12" />
        <path d={edge} stroke="url(#rim)" strokeWidth="2" fill="none" />
        <path d={edge} transform="translate(0 38)" stroke="#000" strokeWidth="2" fill="none" />
        <g transform="matrix(1 .528 0 1 -174 18)">
          {Array.from({ length: 25 }, (_, i) => (
            <rect key={i} x={i * 4.1} width="2.5" height="18" rx="1" fill="#040405" stroke="#ffffff27" strokeWidth=".6" />
          ))}
          {[119, 130, 141].map((x, i) => (
            <circle className="led" key={x} cx={x} cy="9" r="2.6" fill="#ffd0e2" style={{ animationDelay: `${-level - i * .35}s` }} />
          ))}
        </g>
        <g transform="matrix(1 -.528 0 1 26 114)">
          <rect width="143" height="6" rx="3" fill="#040306" stroke="#ffffff30" />
          <rect className="power" x="3" y="2" width="136" height="2" rx="1" fill="#c5d3de" />
        </g>
        {level === 0 ? (
          <g transform="matrix(1 .528 -1 .528 0 -52)">
            <path d="M0 0H96V12H12V96H0Z" fill="#fff" />
            <rect x="24" y="24" width="24" height="24" fill="#f476ac" className="power" />
          </g>
        ) : (
          <path d={lid} transform="scale(.91)" fill="url(#core)" stroke="#becad7" className="power" />
        )}
      </g>
    </g>
  );
}

export function ServerStack() {
  const [expanded, setExpanded] = useState(false);
  const [paused, setPaused] = useState(false);

  useEffect(() => {
    const site = document.querySelector<HTMLElement>('.site');
    if (!site) return;
    site.dataset.motion = paused ? 'off' : 'on';
    return () => { delete site.dataset.motion; };
  }, [paused]);

  return (
    <div className="stack-stage">
      <button type="button" className="stack" aria-label="Spread server layers"
        aria-pressed={expanded} onClick={() => setExpanded(!expanded)}>
        <svg viewBox="-320 -210 640 560" aria-hidden="true" fill="none">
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
            <pattern id="board" width="88" height="46.5" patternUnits="userSpaceOnUse">
              <path d="M0 0L88 46.5M0 46.5L88 0" stroke="#aaa1c6" strokeOpacity=".15" strokeWidth=".8" />
              <circle cx="44" cy="23.25" r="1.5" fill="#ada6bd" opacity=".4" />
            </pattern>
          </defs>
          <g className="traces">
            <rect x="-540" y="-310" width="1080" height="800" fill="url(#board)" />
            {[-1,1].map(side => (
              <g key={side} transform={`scale(${side} 1)`}>
                {[-1,1].map(direction => (
                  <g key={direction} transform={`translate(0 139.5) scale(1 ${direction})`}>
                    {[0,1,2].map(i => {
                      const d = `M0 ${-46.5*i} l220 116.25 88 -46.5 220 116.25`;
                      return <g key={i}>
                        <path d={d} stroke="#78808c" opacity=".55" />
                        <path d={d} stroke="#e1ecff" strokeWidth="2" className="packet"
                          style={{ animationDelay: `${-i * 1.2 - side - direction * .6}s` }} />
                      </g>;
                    })}
                  </g>
                ))}
              </g>
            ))}
          </g>
          <g className="floating">
            {[2,1,0].map(level => <Blade key={level} level={level} />)}
          </g>
        </svg>
      </button>
      <button type="button" className="motion-toggle" onClick={() => setPaused(!paused)}
        aria-label={paused ? 'Resume animations' : 'Pause animations'}>
        {paused ? <Play size={14} /> : <Pause size={14} />}
      </button>
    </div>
  );
}

import { memo } from 'react';

export type Phase = 'idle' | 'preparing' | 'listening' | 'transcribing' | 'thinking' | 'attention' | 'speaking';

const tau = 2 * Math.PI;
const point = (x: number, y: number) => x.toFixed(1) + ' ' + y.toFixed(1);
const polar = (r: number, t: number) => point(r * Math.cos(t), r * Math.sin(t));

// Static paths, constructed once when Jarvis is first opened. The compositor moves whole layers,
// so there is no frame loop or analyser reading the microphone just to draw a visualization.
function ticks(major: boolean) {
  let d = '';
  for (let i = 0; i < 180; i++) {
    if ((i % 5 === 0) !== major) continue;
    const t = i / 180 * tau;
    d += 'M' + polar(203, t) + 'L' + polar(i % 15 === 0 ? 215 : major ? 210 : 206, t);
  }
  return d;
}

function filament(band: number) {
  const phase = band / 46 * tau;
  let path = '';
  for (let step = 0; step <= 144; step++) {
    const angle = step / 144 * tau;
    const r = 113 + 17 * Math.cos(phase * 2 + angle * 3) + 11 * Math.sin(phase - angle * 2) + 9 * Math.cos(angle * 5 - phase);
    const y = r * Math.sin(angle) * (0.72 + 0.27 * Math.sin(phase));
    path += (step === 0 ? 'M' : 'L') + point(r * Math.cos(angle) + 6 * Math.sin(phase), y + 11 * Math.sin(phase + angle));
  }
  return path + 'Z';
}

function constellation() {
  let d = '';
  // Project evenly spaced points on a sphere. The rim is denser than the centre.
  for (let i = 0; i < 1350; i++) {
    const y = (i + 0.5) / 675 - 1;
    const x = Math.sqrt(1 - y * y) * Math.cos(i * 2.399963);
    const r = 147 + Math.sin(i * 0.7) * 5;
    d += 'M' + point(x * r, y * r) + 'h0.3';
  }
  return d;
}

const sphere = constellation();
const major = ticks(true);
const minor = ticks(false);
const lines = Array.from({ length: 46 }, (_, i) => filament(i)).join('');

// The rings and the centre light express the state of the assistant, not a percentage or a fake audio level.
export const Core = memo(function Core({ phase }: { phase: Phase }) {
  return <div className="j-core" data-phase={phase} aria-hidden="true">
    <svg className="j-orbit" viewBox="-224 -224 448 448" fill="none" stroke="currentColor">
      <circle r="216" strokeOpacity=".16" strokeWidth=".6" />
      <circle r="192" strokeOpacity=".4" strokeDasharray="1 5" />
      <path d={minor} strokeOpacity=".43" />
      <path d={major} strokeOpacity=".84" />
      <circle r="177" strokeOpacity=".27" strokeWidth=".8" />
      <circle r="168" strokeOpacity=".4" strokeWidth=".65" strokeDasharray="93 12 60 190" />
      <g className="j-dial">
        <circle r="199" pathLength="100" strokeWidth="2.2" strokeDasharray="9 3 1 22 5 7 1 21 14 17" />
        <circle cx="0" cy="-177" r="3.5" fill="currentColor" stroke="none" />
        <circle cx="0" cy="-177" r="8" strokeOpacity=".5" />
        <circle cx="177" cy="0" r="2.4" fill="currentColor" stroke="none" />
      </g>
    </svg>
    <svg className="j-plasma" viewBox="-224 -224 448 448" fill="none">
      <defs>
        <linearGradient id="j-thread" x1=".18" y1="0" x2=".82" y2="1">
          <stop stopColor="currentColor"/><stop offset=".36" stopColor="var(--j-deep)" />
          <stop offset=".65" stopColor="currentColor"/><stop offset="1" stopColor="var(--j-deep)" />
        </linearGradient>
      </defs>
      <path d={sphere} stroke="currentColor" strokeLinecap="round" strokeWidth="1.3" opacity=".65" />
      <path d={lines} stroke="url(#j-thread)" strokeWidth=".85" opacity=".68" />
    </svg>
    <div className="j-heart" />
  </div>;
});

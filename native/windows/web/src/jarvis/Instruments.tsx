import { memo, useEffect, useId, useMemo, useState } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { startVisibleInterval } from '../app/visibility';
import { Icon } from '../icons/Icon';
import { macHost } from '../shell/menu';
import { gigabytes, percent, ratio, type SystemState } from './system';
import { localClock, nextJobs } from './work';

export const Clock = memo(function Clock() {
  const [now, set] = useState(() => new Date());
  useEffect(() => startVisibleInterval(1000, () => set(new Date()), { runOnResume: true }), []);
  const formatter = useMemo(() => new Intl.DateTimeFormat(document.documentElement.lang || undefined, {
    month: 'short', day: 'numeric', weekday: 'short',
  }), []);
  const [hours, minutes, seconds] = localClock(now);
  return <time className="j-clock" dateTime={now.toISOString()}>
    <span>{formatter.format(now)}</span><strong>{hours}:{minutes}<span>:{seconds}</span></strong>
  </time>;
});

function LoadChart({ history }: { history: readonly (number | null)[] }) {
  const gradient = useId();
  const samples = history.slice(history.lastIndexOf(null) + 1);
  const path = samples.map((cpu, index) => {
    const x = (30 - samples.length + index) * 10;
    const y = 51 - 0.48 * (cpu ?? 0);
    return (index === 0 ? 'M' : 'L') + x + ' ' + y.toFixed(1);
  }).join(' ');
  const last = samples.at(-1);
  return (
    <svg viewBox="0 0 290 54" className="j-trace" preserveAspectRatio="none" aria-hidden="true">
      <defs>
        <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
          <stop stopColor="currentColor" stopOpacity=".32" />
          <stop offset="1" stopColor="currentColor" stopOpacity=".02" />
        </linearGradient>
      </defs>
      <path d="M0 3H290 M0 27H290 M0 51H290" stroke="currentColor" strokeOpacity=".16" strokeDasharray="2 3" />
      {samples.length > 1 && <>
        <path d={path + ' L290 54 H' + (30 - samples.length) * 10 + 'Z'} fill={'url(#' + gradient + ')'} />
        <path d={path} fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
      </>}
      {last != null && <circle cx="290" cy={51 - 0.48 * last} r="2.8" fill="currentColor" />}
    </svg>
  );
}

function Meter({ title, value, detail }: { title: string; value: number | null; detail: string }) {
  return <div className="j-meter">
    <div className="j-key"><span>{title}</span><strong>{percent(value)}</strong></div>
    <div className="j-meter-track" aria-hidden="true"><i style={{ width: (value ?? 0) + '%' }} /></div>
    {value != null && <span className="j-detail">{detail}</span>}
  </div>;
}

export const Instruments = memo(function Instruments({ system }: { system: SystemState }) {
  const { t } = useServices();
  const { sample, history, failed } = system;
  const memory = ratio(sample?.memoryUsedBytes, sample?.memoryTotalBytes);
  const free = ratio(sample?.diskFreeBytes, sample?.diskTotalBytes);
  const uptime = sample?.uptimeSeconds;
  return <section className="j-panel j-system" aria-label={t('jarvis.system')}>
    <h2><Icon name="monitor" size={17} />{t(macHost() ? 'jarvis.mac' : 'jarvis.system')}
      {sample?.batteryPercent != null && <span className="j-power">
        {sample.charging && <Icon name="zap" size={13} />} {t('jarvis.battery', { percent: percent(sample.batteryPercent) })}
      </span>}
    </h2>
    {failed || !macHost() ? <p className="j-empty">{t(failed ? 'jarvis.system.error' : 'jarvis.system.macOnly')}</p> :
      <>
        <div className="j-cpu">
          <div className="j-key"><span>{t('jarvis.cpu')}</span>
            <strong>{sample?.cpuPercent == null ? t('jarvis.measuring') : percent(sample.cpuPercent)}</strong></div>
          <LoadChart history={history} />
        </div>
        <Meter title={t('jarvis.memory')} value={memory} detail={t('jarvis.used', {
          used: gigabytes(sample?.memoryUsedBytes, true), total: gigabytes(sample?.memoryTotalBytes, true),
        })} />
        <Meter title={t('jarvis.disk')} value={free == null ? null : 100 - free} detail={t('jarvis.free', {
          free: gigabytes(sample?.diskFreeBytes), total: gigabytes(sample?.diskTotalBytes),
        })} />
        {uptime != null && <div className="j-uptime"><Icon name="clock" size={13} />{t('jarvis.uptime')}
          <span>{t('jarvis.duration', { hours: Math.floor(uptime / 3600), minutes: Math.floor(uptime / 60) % 60 })}</span></div>}
      </>
    }
  </section>;
});

export const Schedule = memo(function Schedule({ onBot }: { onBot: (id: string) => void }) {
  const { t } = useServices();
  const { enabled, bots, paused } = useStoreSelector(state => ({
    enabled: state.snapshot?.botsEnabled !== false, bots: state.shell?.bots, paused: state.shell?.automationPaused,
  }), shallowEqual);
  const [now, setNow] = useState(Date.now);
  useEffect(() => startVisibleInterval(30_000, () => setNow(Date.now()), { runOnResume: true }), []);
  if (!enabled) return null;
  const jobs = nextJobs(bots ?? [], now);
  return <section className="j-panel j-schedule">
    <h2><Icon name="clock-fading" size={17} />{t('jarvis.schedule')}</h2>
    {paused || !jobs.length ? <p className="j-empty">{t(paused ? 'automation.paused.banner' : 'jarvis.schedule.empty')}</p> :
      jobs.map(job => {
        const date = new Date(job.nextRun!);
        const when = date.toDateString() === new Date(now).toDateString()
          ? localClock(date).slice(0, 2).join(':')
          : date.toLocaleString(document.documentElement.lang || undefined, { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit', hour12: false });
        return <button key={job.id} type="button" className="j-job" onClick={() => onBot(job.id)}>
          <time dateTime={job.nextRun}>{when}</time>
          <span><strong>{job.nextJob || '@' + job.handle}</strong>{job.nextJob && <small>{'@' + job.handle}</small>}</span>
        </button>;
      })}
  </section>;
});

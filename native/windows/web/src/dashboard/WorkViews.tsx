import { useMemo, useState, type ReactNode } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { useOffers } from '../app/offers';
import { openLoopDetail } from '../loops/events';
import { formatElapsed, loopRowText } from '../loops/model';
import { useNow } from '../loops/useNow';
import { useOpenRow } from './NowRows';
import { families, jobsOf, retryText, spans, states, type Job, type Span, type Status } from './work';
import './work.css';

export type WorkMode = 'map' | 'time' | 'all';
type PickJob = (job: Job, span?: Span) => void;
const batch = 80;

function Badge({ status }: { status: Status }) {
  const { t } = useServices();
  return <span className="job-badge" data-state={status}>{t('dashboard.job.' + status)}</span>;
}

function Node({ job, selected, pick, list }: { job: Job; selected: boolean; pick: PickJob; list?: boolean }) {
  const { t } = useServices();
  const { pane, loop } = job;
  const progress = job.status === 'offline' ? undefined : pane?.now;
  return (
    <button className={'job-node' + (list ? ' job-line' : '')} type="button" aria-pressed={selected} onClick={() => pick(job)}>
      <strong>{job.title}</strong>
      <small>{[loop && t('transcript.source.loop'), job.owner, list && job.place].filter(Boolean).join(' · ')}</small>
      <Badge status={job.status} />
      {!list && progress && progress.total > 0 && <span className="job-progress">
        <progress max={progress.total} value={progress.done} />{t('dashboard.row.steps', { done: progress.done, total: progress.total })}
      </span>}
      {list && <small>{job.status !== 'offline' && (progress?.clock || (job.at ? stamp(job.at) : ''))}</small>}
    </button>
  );
}

function Detail({ job, span, mode, switchTo }: { job: Job; span?: Span; mode: WorkMode; switchTo: (mode: WorkMode) => void }) {
  const { t, store, bridge } = useServices();
  const open = useOpenRow();
  const { pane, loop, loopKey, status } = job;
  const offline = status === 'offline';
  const offers = useOffers();
  const canOpen = pane && offers.has('selectSession', pane.id) && !offers.off('selectSession', pane.id);
  const retry = canOpen && offers.has('updateDraft', pane.id) && !offers.off('updateDraft', pane.id)
    && offers.has('send', pane.id) && !offers.off('send', pane.id) ? retryText(job) : undefined;
  const steps = useStoreSelector(state => pane && state.shell?.dashboard?.steps?.[pane.id]);
  const words = [loop && loopRowText(loop, t).detail, pane?.now?.line, pane?.activity, job.result, loop?.stopDetail?.message,
    !loop && status === 'failed' && job.session?.logs?.at(-1)?.kind === 'error' && job.session.logs.at(-1)?.text]
    .filter(Boolean);
  function edit() {
    if (!retry || !pane) return;
    const state = store.getState();
    const current = jobsOf(state).find(item => item.key === job.key);
    if (!current || current.session !== job.session || retryText(current) !== retry) return;
    void bridge.call('updateDraft', { paneId: pane.id, text: retry }).catch(() => {});
    store.dispatch({ kind: 'fill', paneId: pane.id, text: retry, append: true });
    open(current);
  }
  return (
    <section key={job.key} className="job-panel job-detail" aria-label={job.title}>
      <div className="job-head"><Badge status={status} /><small>{[job.place, job.owner].filter(Boolean).join(' · ')}</small></div>
      <h3>{job.title}</h3>
      {span && <p><b>{t(span.wait ? 'dashboard.job.waiting' : 'dashboard.elapsed')} · {formatElapsed(span.end - span.start, t)}</b>
        {'　'}{stamp(span.start)} – {stamp(span.end)} {span.live && t('dashboard.live')} {span.detail}</p>}
      {offline ? <p>{t('dashboard.disconnected')}</p> : <>
        {Array.from(new Set(words)).map((line, i) => <p key={i}>{line}</p>)}
        {steps && steps.length > 0 && <ol className="now-steps">{steps.map((step, index) =>
          <li key={index} aria-current={step.tone === 'run' ? 'step' : undefined}>{step.text}</li>)}</ol>}
        {retry && <details><summary>{t('dashboard.original')}</summary><p>{retry}</p></details>}
        <div className="job-head">
          {canOpen && <button type="button" className="dashboard-button strong" onClick={() => open(job)}>
            {t(status === 'waiting' ? 'dashboard.decision' : status === 'done' ? 'dashboard.result' : 'dashboard.openPane')}
          </button>}
          {loopKey && <button type="button" className="dashboard-button" onClick={() => openLoopDetail(loopKey, true)}>{t('dashboard.openLoop')}</button>}
          {retry && <button type="button" className="dashboard-button" onClick={edit}>{t('dashboard.edit')}</button>}
        </div>
      </>}
      {mode === 'all' && <div className="job-head">{(['map','time'] as const).map(next =>
        <button type="button" className="work-link" key={next} onClick={() => switchTo(next)}>{t('dashboard.by.' + next)}</button>)}</div>}
    </section>
  );
}

function stamp(ms: number) {
  const d = new Date(ms);
  return [d.getFullYear(), String(d.getMonth()+1).padStart(2,'0'), String(d.getDate()).padStart(2,'0')].join('-') + ' ' + d.toTimeString().slice(0,8);
}

function Timeline({ group, selected, spanId, pick, detail }: {
  group: Job[]; selected: Job; spanId?: string; pick: PickJob; detail: (span?: Span) => ReactNode;
}) {
  const { t } = useServices();
  const permissions = useStoreSelector(s => s.permissions);
  const now = useNow(group.some(job => job.status === 'running' || job.status === 'waiting'), 5000);
  const [limit, setLimit] = useState(batch);
  const rows = group.flatMap(job => {
    const entries = spans(job, permissions, now);
    return (entries.length ? entries : [undefined]).map(span => ({ job, span }));
  });
  let min = Infinity, max = -Infinity;
  for (const { span } of rows) if (span) {
    min = Math.min(min, span.start);
    max = Math.max(max, span.end);
  }
  const width = Math.max(1, max - min);
  const current = rows.find(({ job, span }) => selected === job && (!spanId || span?.id === spanId))?.span;
  return <>
    <section className="job-panel job-chart">
      {min <= max ? <div className="job-axis"><span>{stamp(min)}</span><span>{stamp(max)}</span></div> : <small>{t('dashboard.noTime')}</small>}
      {rows.slice(0, limit).map(({ job, span }) => (
        <div key={job.key + '/' + (span?.id ?? '')} className="job-track">
          <button type="button" className="job-name" aria-pressed={job === selected && span === current} onClick={() => pick(job, span)}>
            <strong>{job.title}</strong><small>{job.owner}</small>
          </button>
          <div className="job-rail">
            {span ? <button type="button" className="job-span" data-wait={span.wait} aria-pressed={job === selected && span === current}
              aria-label={[job.title, t(span.wait ? 'dashboard.job.waiting' : 'dashboard.elapsed'), stamp(span.start), stamp(span.end)].join(' · ')}
              style={{ left: 'min(calc(100% - 3px), ' + (span.start - min) / width * 100 + '%)', width: (span.end - span.start) / width * 100 + '%' }}
              onClick={() => pick(job, span)}>{formatElapsed(span.end - span.start, t)}</button> : <small>{t('dashboard.noTime')}</small>}
          </div>
        </div>
      ))}
      {rows.length > limit && <button className="work-link" onClick={() => setLimit(limit + batch)}>{t('dashboard.more')}</button>}
      <div className="job-head"><span className="job-badge" data-state="running">{t('dashboard.elapsed')}</span><Badge status="waiting" /></div>
    </section>
    {detail(current)}
  </>;
}

export function WorkViews({ mode, switchTo }: { mode: WorkMode; switchTo: (mode: WorkMode) => void }) {
  const { t } = useServices();
  const input = useStoreSelector(({ shell, snapshot, loops, remoteLoops }) => ({ shell, snapshot, loops, remoteLoops }), shallowEqual);
  const jobs = useMemo(() => jobsOf(input), [input]);
  const { groups, roots } = useMemo(() => families(jobs), [jobs]);
  const [choice, setChoice] = useState<{ key: string; spanId?: string } | undefined>(() =>
    mode !== 'all' && jobs[0] ? { key: jobs[0].key } : undefined);
  const [filter, setFilter] = useState<Status>();
  const [limit, setLimit] = useState(batch);
  const pick: PickJob = (job, span) => {
    setChoice({ key: job.key, spanId: span?.id });
    if (filter && filter !== job.status) setFilter(undefined);
  };
  const selected = jobs.find(job => job.key === choice?.key);
  const detail = (job: Job, span?: Span) => <Detail job={job} span={span} mode={mode} switchTo={switchTo} />;
  if (!jobs.length) return <p className="dashboard-empty">{t('dashboard.noJobs')}</p>;
  if (mode === 'all') {
    const counts = new Map<Status, number>();
    for (const job of jobs) counts.set(job.status, (counts.get(job.status) ?? 0) + 1);
    const shown = jobs.filter(job => !filter || job.status === filter);
    return <div className="job-view">
      <div className="job-stack" aria-hidden="true">{states.map(state => counts.has(state) &&
        <span key={state} data-state={state} style={{flex: counts.get(state)}} />)}</div>
      <div className="job-head">{[undefined, ...states].map(state =>
        <button type="button" className="dashboard-button" key={state ?? 'all'} aria-pressed={filter === state}
          onClick={() => { setFilter(state); setChoice(undefined); setLimit(batch); }}>
          {t(state ? 'dashboard.job.' + state : 'dashboard.by.all')} {state ? counts.get(state) ?? 0 : jobs.length}
        </button>)}</div>
      {!shown.length && <p>{t('dashboard.noJobs')}</p>}
      {!!shown.length && <div className="job-panel job-list">{shown.slice(0, limit).map(job =>
        <Node list key={job.key} job={job} selected={job === selected} pick={pick} />)}</div>}
      {shown.length > limit && <button className="work-link" onClick={() => setLimit(limit + batch)}>{t('dashboard.more')}</button>}
      {selected && shown.includes(selected) && detail(selected)}
    </div>;
  }
  const current = selected ?? jobs[0]!;
  const root = roots.get(current)!;
  const group = groups.get(root)!;
  const children = group.slice(1);
  return <div className="job-view">
    <div className="job-head">
      <select aria-label={t('dashboard.root')} value={root.key} onChange={e => {
        const next = jobs.find(job => job.key === e.target.value);
        if (next) { pick(next); setLimit(batch); }
      }}>
        {Array.from(groups.keys(), job => <option key={job.key} value={job.key}>{[job.place, job.title].filter(Boolean).join(' · ')}</option>)}
      </select>
      <button type="button" className="work-link" onClick={() => switchTo(mode === 'time' ? 'map' : 'time')}>
        {t(mode === 'time' ? 'dashboard.by.map' : 'dashboard.by.time')}</button>
    </div>
    <div className="job-head"><h2>{root.loop?.title || root.title}</h2><small>{t('dashboard.summary', {
      loops: group.filter(job => job.loop).length,
      agents: group.filter(job => job.status === 'running' && job.pane?.kind === 'claude' && (job.pane.now || job.pane.tone === 'run' || job.session?.status === 'running')).length,
      done: group.filter(job => job.status === 'done').length,
    })}</small></div>
    {mode === 'time' ? <Timeline key={root.key} group={group} selected={current} pick={pick} spanId={choice?.spanId} detail={span => detail(current, span)} /> : <>
      <section className="job-panel job-tree">
        <Node job={root} selected={current === root} pick={pick} />
        {children.length ? <div className="job-branches">
          {children.slice(0, limit).map(job => <div key={job.key}>
            {job.parent !== root && <small>↳ {job.parent?.title}</small>}
            <Node job={job} selected={current === job} pick={pick} />
          </div>)}
          {children.length > limit && <button className="work-link" onClick={() => setLimit(limit + batch)}>{t('dashboard.more')}</button>}
        </div> : <small>{t('dashboard.single')}</small>}
      </section>
      {detail(current)}
    </>}
  </div>;
}

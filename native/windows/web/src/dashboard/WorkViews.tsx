import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { useOffers } from '../app/offers';
import { ProviderMark } from '../conversation/ProviderMark';
import { Icon } from '../icons/Icon';
import type { Translate } from '../i18n/locale';
import { openLoopDetail } from '../loops/events';
import { formatElapsed, loopRowText } from '../loops/model';
import { useNow } from '../loops/useNow';
import { useOpenRow } from './NowRows';
import { useRetry } from './retry';
import { families, jobsOf, spans, states, type Job, type Span, type Status } from './work';
import './work.css';

export type WorkMode = 'map' | 'time' | 'all';
type PickJob = (job: Job, span?: Span) => void;
const batch = 80;

// Keep the first pages intact and include at most one extra selection from a later page.
function pageWithSelection<T>(items: T[], limit: number, selected?: T) {
  const page = items.slice(0, limit);
  if (selected && !page.includes(selected)) page.push(selected);
  return page;
}

function useReveal<T extends HTMLElement>(key?: string) {
  const target = useRef<T>(null);
  useLayoutEffect(() => {
    if (key) target.current?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [key]);
  return target;
}

function Owner({ job, list }: { job: Job; list?: boolean }) {
  const { t } = useServices();
  const label = [job.loop && t('transcript.source.loop'), job.owner, list && job.place].filter(Boolean).join(' · ');
  return <small title={label}>
    {job.pane?.kind === 'claude' && <ProviderMark provider={job.pane.provider} size={12} />}{label}
  </small>;
}

function Badge({ status }: { status: Status }) {
  const { t } = useServices();
  return <span className="job-badge" data-state={status}>{t('dashboard.job.' + status)}</span>;
}

function Node({ job, selected, pick, list }: { job: Job; selected: boolean; pick: PickJob; list?: boolean }) {
  const { t } = useServices();
  const target = useReveal<HTMLButtonElement>(selected ? job.key : undefined);
  const { pane } = job;
  const progress = job.status === 'offline' ? undefined : pane?.now;
  return (
    <button ref={target} className={'job-node' + (list ? ' job-line' : '')} type="button" aria-pressed={selected} onClick={() => pick(job)}>
      <strong title={job.title}>{job.title}</strong>
      <Owner job={job} list={list} />
      <Badge status={job.status} />
      {!list && progress && progress.total > 0 && <span className="job-progress">
        <progress max={progress.total} value={progress.done} />{t('dashboard.row.steps', { done: progress.done, total: progress.total })}
      </span>}
      {list && <small>{job.status !== 'offline' && (progress?.clock || (job.at ? stamp(job.at) : ''))}</small>}
    </button>
  );
}

function spanLabel(span: Span, t: Translate) {
  if (span.wait) return t('dashboard.job.waiting');
  const round = span.iteration != null ? t('loop.ui.iterationNumber', { n: span.iteration })
    : span.improvement != null ? t('loop.ui.improve.title') + ' ' + t('loop.ui.improve.round', { n: span.improvement }) : '';
  return [round, t('dashboard.elapsed')].filter(Boolean).join(' · ');
}

function WorkMap({ root, children, current, pick }: {
  root: Job; children: Job[]; current: Job; pick: PickJob;
}) {
  const { t } = useServices();
  const open = useOpenRow();
  const offers = useOffers();
  const [limit, setLimit] = useState(batch);
  const parent = root.pane;
  const done = children.filter(job => job.status === 'done').length;
  const path = new Set<Job>();
  for (let job: Job | undefined = current; job && !path.has(job); job = job.parent) {
    path.add(job);
    if (job === root) break;
  }
  const visible = pageWithSelection(children, limit, current === root ? undefined : current);
  return <section className={'job-panel job-tree' + (children.length ? ' grouped' : '')}>
    <Node job={root} selected={current === root} pick={pick} />
    {children.length ? <>
      <div className="job-branches">
        {visible.map(job => <div key={job.key} data-path={path.has(job)}>
          {job.parent && job.parent !== root && <button type="button" className="job-ancestor" title={job.parent.title} onClick={() => pick(job.parent!)}>
            ↳ {job.parent.title}
          </button>}
          <Node job={job} selected={current === job} pick={pick} />
          <span className="job-join" aria-hidden="true" />
        </div>)}
        {children.length > visible.length && <button className="work-link" onClick={() => setLimit(limit + batch)}>{t('dashboard.more')}</button>}
      </div>
      <div className="job-results">
        <strong>{t('dashboard.results')}</strong>
        <span>{t('dashboard.children', { done, pending: children.length - done })}</span>
        <small>{t('dashboard.reportNote')}</small>
        {parent && root.status !== 'offline' && offers.has('selectSession', parent.id) && !offers.off('selectSession', parent.id)
          && <button type="button" className="work-link" onClick={() => open(root)}>{t('dashboard.parentResult')}</button>}
      </div>
    </> : <small>{t('dashboard.single')}</small>}
  </section>;
}

function Detail({ job, span, mode, switchTo }: { job: Job; span?: Span; mode: WorkMode; switchTo: (mode: WorkMode) => void }) {
  const { t } = useServices();
  const open = useOpenRow();
  const { pane, loop, loopKey, status } = job;
  const offline = status === 'offline';
  const offers = useOffers();
  const canOpen = pane && offers.has('selectSession', pane.id) && !offers.off('selectSession', pane.id);
  const retry = useRetry(job);
  const panel = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    if (mode !== 'all') return;
    panel.current?.focus({ preventScroll: true });
    panel.current?.scrollIntoView?.({ block: 'nearest' });
  }, [job.key, mode]);
  const steps = useStoreSelector(state => pane && state.shell?.dashboard?.steps?.[pane.id]);
  const words = [loop && loopRowText(loop, t).detail, pane?.now?.line, pane?.activity, job.result, loop?.stopDetail?.message,
    !loop && status === 'failed' && job.session?.logs?.at(-1)?.kind === 'error' && job.session.logs.at(-1)?.text]
    .filter(Boolean);
  return (
    <section key={job.key} ref={panel} tabIndex={-1} className="job-panel job-detail" aria-label={job.title}>
      <div className="job-head"><Badge status={status} /><small>{[job.place, job.owner].filter(Boolean).join(' · ')}</small></div>
      <h3>{job.title}</h3>
      {span && <p><b>{spanLabel(span, t)} · {formatElapsed(span.end - span.start, t)}</b>
        {'　'}{stamp(span.start)} – {stamp(span.end)} {span.live && t('dashboard.live')} {span.detail}</p>}
      {offline ? <p>{t('dashboard.disconnected')}</p> : <>
        <div className="job-description">
          {Array.from(new Set(words)).map((line, i) => <p key={i}>{line}</p>)}
          {steps && steps.length > 0 && <ol className="now-steps">{steps.map((step, index) =>
            <li key={index} aria-current={step.tone === 'run' ? 'step' : undefined}>{step.text}</li>)}</ol>}
          {retry && <details><summary>{t('dashboard.original')}</summary><p>{retry.text}</p></details>}
        </div>
        <div className="job-head">
          {canOpen && <button type="button" className="dashboard-button strong" onClick={() => open(job)}>
            {t(status === 'waiting' ? 'dashboard.decision' : status === 'done' ? 'dashboard.result' : 'dashboard.openPane')}
          </button>}
          {loopKey && <button type="button" className="dashboard-button" onClick={() => openLoopDetail(loopKey, true)}>{t('dashboard.openLoop')}</button>}
          {retry && <button type="button" className="dashboard-button" onClick={retry.edit}>{t('dashboard.edit')}</button>}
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
  const current = rows.find(({ job, span }) => selected === job && (!spanId || span?.id === spanId))
    ?? rows.find(row => row.job === selected);
  const visible = pageWithSelection(rows, limit, current);
  const target = useReveal<HTMLDivElement>(selected.key + '/' + (current?.span?.id ?? ''));
  return <>
    <section className="job-panel job-chart">
      {min <= max ? <>
        <div className="job-range">{stamp(min)} – {stamp(max)}</div>
        <div className="job-axis">{[0, 1, 2, 3, 4].map(n => {
          const time = stamp(min + (max - min) * n / 4);
          return <span key={n} title={time}>{time.slice(width >= 86400000 ? 5 : 11, width >= 86400000 ? 16 : 19)}</span>;
        })}</div>
      </> : <small>{t('dashboard.noTime')}</small>}
      {visible.map(row => {
        const { job, span } = row;
        const elapsed = span && formatElapsed(span.end - span.start, t);
        const label = span && [job.title, spanLabel(span, t), elapsed, stamp(span.start), stamp(span.end)].join(' · ');
        return <div key={job.key + '/' + (span?.id ?? '')} ref={row === current ? target : undefined} className="job-track">
          <button type="button" className="job-name" aria-pressed={row === current} onClick={() => pick(job, span)}>
            <strong title={job.title}>{job.title}</strong><Owner job={job} />
            {span && <span className="job-duration" title={label}>
              <span className="job-span-label">{span.wait && <Icon name="hourglass" size={12} />}{spanLabel(span, t)}</span>
              <time>{elapsed}</time>
            </span>}
          </button>
          <div className="job-rail">
            {span ? <button type="button" className="job-span" data-wait={span.wait} aria-pressed={row === current}
              aria-label={label} title={label}
              style={{ left: 'min(calc(100% - 3px), ' + (span.start - min) / width * 100 + '%)', width: (span.end - span.start) / width * 100 + '%' }}
              onClick={() => pick(job, span)}><span>{elapsed}</span></button> : <small>{t('dashboard.noTime')}</small>}
          </div>
        </div>;
      })}
      {rows.length > visible.length && <button className="work-link" onClick={() => setLimit(limit + batch)}>{t('dashboard.more')}</button>}
      <div className="job-head"><span className="job-badge" data-state="running">{t('dashboard.elapsed')}</span><Badge status="waiting" /></div>
    </section>
    {detail(current?.span)}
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
    const visible = pageWithSelection(shown, limit, selected && shown.includes(selected) ? selected : undefined);
    return <div className="job-view">
      <div className="job-stack" aria-hidden="true">{states.map(state => counts.has(state) &&
        <span key={state} data-state={state} style={{flex: counts.get(state)}} />)}</div>
      <div className="job-head">{[undefined, ...states].map(state =>
        <button type="button" className="dashboard-button" key={state ?? 'all'} aria-pressed={filter === state}
          onClick={() => { setFilter(state); setChoice(undefined); setLimit(batch); }}>
          {t(state ? 'dashboard.job.' + state : 'dashboard.by.all')} {state ? counts.get(state) ?? 0 : jobs.length}
        </button>)}</div>
      {!shown.length && <p>{t('dashboard.noJobs')}</p>}
      {!!shown.length && <div className="job-panel job-list">{visible.map(job =>
        <Node list key={job.key} job={job} selected={job === selected} pick={pick} />)}</div>}
      {shown.length > visible.length && <button className="work-link" onClick={() => setLimit(limit + batch)}>{t('dashboard.more')}</button>}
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
        if (next) pick(next);
      }}>
        {Array.from(groups.keys(), job => <option key={job.key} value={job.key}>{[job.place, job.title].filter(Boolean).join(' · ')}</option>)}
      </select>
      <button type="button" className="work-link" onClick={() => switchTo(mode === 'time' ? 'map' : 'time')}>
        {t(mode === 'time' ? 'dashboard.by.map' : 'dashboard.by.time')}</button>
    </div>
    <div className="job-head"><h2 title={root.loop?.title || root.title}>{root.loop?.title || root.title}</h2><small>{t('dashboard.summary', {
      loops: group.filter(job => job.loop).length,
      agents: group.filter(job => job.status === 'running' && job.pane?.kind === 'claude' && (job.pane.now || job.pane.tone === 'run' || job.session?.status === 'running')).length,
      done: group.filter(job => job.status === 'done').length,
    })}</small></div>
    {mode === 'time' ? <Timeline key={root.key} group={group} selected={current} pick={pick} spanId={choice?.spanId} detail={span => detail(current, span)} /> : <>
      <WorkMap key={root.key} root={root} children={children} current={current} pick={pick} />
      {detail(current)}
    </>}
  </div>;
}

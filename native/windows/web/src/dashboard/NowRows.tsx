// MC-585: the rows of 작업 현황 by state: what stopped short, what is under way (its steps unfold), what ended today, and the panes at rest.
import { useId, type ReactNode } from 'react';
import { useServices } from '../app/context';
import { ProviderMark } from '../conversation/ProviderMark';
import { Icon } from '../icons/Icon';
import { closeLoopDetail, openLoopDetail } from '../loops/events';
import { BetaBadge, StatusGlyph, useCall, useShell } from '../shell/parts';
import type { DashboardModel, PaneInfo } from '../shell/types';
import { kindOf, placeOf, rowWords, stepsOf, type EndedRow, type NowRow } from './nowGroups';

/** Shows a row's pane, or the detail of a loop whose pane is gone. */
export function useOpenRow(): (row: NowRow) => void {
  const call = useCall();
  return ({ pane, loop }) => {
    if (pane) { closeLoopDetail(); call('hideDashboard'); call('selectSession', { id: pane.id }); }
    else if (loop) openLoopDetail(loop.id, true);
  };
}

export function KindChip({ row }: { row: NowRow }) {
  const { t } = useServices();
  const kind = kindOf(row, useShell());
  return kind && <span className="now-kind">{t(kind === 'loop' ? 'transcript.source.loop' : 'transcript.source.bot')}</span>;
}

/** Where the work is and which agent does it. */
function Meta({ row, more }: { row: NowRow; more?: ReactNode }) {
  const { pane } = row;
  const place = placeOf(row, useShell());
  return (
    <span className="now-meta">
      {place && <span className="now-place"><Icon name="folder" size={11} />{place}</span>}
      {pane?.kind === 'claude' && <span className="now-agent"><ProviderMark provider={pane.provider} size={11} />{pane.agentLabel ?? pane.provider}{pane.beta && <BetaBadge />}</span>}
      {more}
    </span>
  );
}

function Title({ row }: { row: NowRow }) {
  return <span className="now-title"><strong>{row.pane?.title || row.loop?.title}</strong><KindChip row={row} /></span>;
}

export function RunningRow({ row, model, now, open, onToggle }: { row: NowRow; model: DashboardModel; now: number; open: boolean; onToggle: () => void }) {
  const { t } = useServices();
  const call = useCall();
  const show = useOpenRow();
  const list = useId();
  const { pane, loop } = row;
  const steps = stepsOf(row, model);
  const words = rowWords(row, t, now);
  const title = pane?.title || loop?.title || '';
  const opens = pane ? t('tooltip.dashboard.openPane', { title }) : t('tooltip.dashboard.openLoop', { title });
  // Without steps there is nothing to unfold: the row goes to its pane.
  const unfolds = steps.length > 0;
  return (
    <div className="now-row" data-testid="now-running-row" data-key={row.key}>
      <div className="now-line">
        <button type="button" className="now-main" aria-expanded={unfolds ? open : undefined} aria-controls={unfolds && open ? list : undefined}
          title={unfolds ? t('tooltip.dashboard.steps') : opens} onClick={unfolds ? onToggle : () => show(row)}>
          <StatusGlyph tone="run" size={18} />
          <span className="now-text">
            <Title row={row} />
            {words.line && <span className="now-doing">
              {words.total > 0 && <span className="now-count" aria-label={t('dashboard.row.steps', { done: words.done, total: words.total })}>{words.done}/{words.total}</span>}
              {words.total > 0 && <span className="now-bar" aria-hidden="true"><span style={{ width: `${Math.round((words.done / words.total) * 100)}%` }} /></span>}
              <span className="now-words">{words.line}</span>
            </span>}
            <Meta row={row} />
          </span>
          {words.time && <span className="now-time">{words.time}</span>}
          {unfolds && <Icon name={open ? 'chevron-down' : 'chevron-right'} size={14} className="now-arrow" />}
        </button>
        <span className="now-does">
          {/* A loop would start its next round: it is stopped on its own page. */}
          {pane?.kind === 'claude' && !loop && (
            <button type="button" className="dashboard-button" data-testid="now-stop" title={t('tooltip.dashboard.stop', { title })} aria-label={t('tooltip.dashboard.stop', { title })}
              onClick={() => call('stop', { paneId: pane.id })}><Icon name="square" size={10} fill />{t('dashboard.row.stop')}</button>
          )}
          <button type="button" className="dashboard-button" data-testid="now-open" title={opens} aria-label={opens}
            onClick={() => show(row)}>{t('dashboard.row.open')}</button>
        </span>
      </div>
      {unfolds && open && (
        <div className="now-more" id={list}>
          <ul className="now-steps">
            {steps.map((step, index) => (
              <li key={index} className={'tone-' + step.tone} aria-current={step.tone === 'run' ? 'step' : undefined}><StatusGlyph tone={step.tone} size={13} /><span>{step.text}</span></li>
            ))}
          </ul>
          {pane?.activity && <p className={'now-last' + (pane.activityError ? ' tone-text-err' : '')}>{t('dashboard.row.lastAction', { action: pane.activity })}</p>}
        </div>
      )}
    </div>
  );
}

/** A run that failed today and was not looked at, or a loop that paused. */
export function StuckRow({ row, model, now }: { row: NowRow; model: DashboardModel; now: number }) {
  const { t } = useServices();
  const show = useOpenRow();
  const { pane, loop } = row;
  const title = loop?.title || pane?.title || '';
  const failed = model.ended?.find((entry) => entry.id === pane?.id);
  const line = loop ? rowWords(row, t, now).line : failed?.result ?? pane?.activity;
  return (
    <button type="button" className="now-row now-main" data-testid="now-stuck-row" data-key={row.key} title={loop ? t('tooltip.dashboard.openLoop', { title }) : t('tooltip.dashboard.openPane', { title })}
      onClick={() => (loop ? openLoopDetail(loop.id, true) : show(row))}>
      <StatusGlyph tone={loop ? 'wait' : 'err'} size={18} />
      <span className="now-text">
        <Title row={row} />
        {line && <span className="now-doing"><span className="now-words">{line}</span></span>}
        <Meta row={row} />
      </span>
      <span className={'now-time ' + (loop ? 'tone-text-wait' : 'tone-text-err')}>{t(loop ? 'loop.ui.state.paused' : 'session.state.error')}{failed && ' · ' + failed.age}</span>
    </button>
  );
}

export function EndedPaneRow({ row }: { row: EndedRow }) {
  const { t } = useServices();
  const show = useOpenRow();
  const { pane } = row;
  return (
    <button type="button" className="now-row now-main" data-testid="now-ended-row" data-key={row.key} title={t('tooltip.dashboard.openPane', { title: pane.title })} onClick={() => show(row)}>
      <StatusGlyph tone={pane.tone} size={18} />
      <span className="now-text">
        <Title row={row} />
        {row.result && <span className="now-doing"><span className="now-words">{row.result}</span></span>}
        <Meta row={row} />
      </span>
      <span className="now-time">{row.age}</span>
    </button>
  );
}

export function RestRow({ pane }: { pane: PaneInfo }) {
  const { t } = useServices();
  const show = useOpenRow();
  const row = { key: pane.id, pane };
  return (
    <button type="button" className="now-row now-main at-rest" data-testid="now-rest-row" data-key={pane.id} title={t('tooltip.dashboard.openPane', { title: pane.title })} onClick={() => show(row)}>
      <StatusGlyph tone={pane.tone} size={14} kind={pane.kind} />
      <span className="now-title">{pane.title}</span>
      <Meta row={row} more={pane.dashMeta && <span>{pane.dashMeta.replace(/^· /, '')}</span>} />
    </button>
  );
}

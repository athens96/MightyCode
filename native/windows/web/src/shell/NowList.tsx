// MC-585: 지금, the sidebar's live list of what is under way in every workspace and what needs the person, under 작업 현황. It folds to its
// heading, which goes on counting; the choice is kept.
import { memo, useId, useState } from 'react';
import { workText } from '@mobile/api/my-work';
import { useServices } from '../app/context';
import { kindOf, placeOf, rowWords, type NowRow } from '../dashboard/nowGroups';
import { useNowGroups } from '../dashboard/useNowGroups';
import { Icon } from '../icons/Icon';
import { openLoopDetail } from '../loops/events';
import { setReviewOpen } from '../review/queue';
import { decisionCounts } from '../review/waiting';
import { keepPref, keptPref } from './botListPrefs';
import { useChoosePane, useShowDashboard } from './choosePane';
import { StatusGlyph } from './parts';
import { openNotices } from './ReportBox';

const foldKey = 'mighty.sidebar.nowFolded';
/** The rows shown at once: the workspaces under them stay in reach. */
const most = 5;

export const NowList = memo(function NowList() {
  const { t } = useServices();
  const text = workText(t);
  const showDashboard = useShowDashboard();
  const choose = useChoosePane();
  const list = useId();
  const [folded, setFolded] = useState(() => keptPref(foldKey) === '1');
  const { shell, groups, approvals, results, counts, now } = useNowGroups();
  // `open`: a row of approvals or results, which says how many and opens their list.
  const rows: { row: NowRow; tone: 'wait' | 'err' | 'run'; line: string; time: string; open?: () => void }[] = [
    ...groups.waiting.map((pane) => ({ row: { key: pane.id, pane }, tone: 'wait' as const, line: pane.pendingRepoConfig ? t('repoConfig.title') : text.breakdown(decisionCounts(pane)), time: '' })),
    ...groups.stuck.map((row) => (row.loop
      ? { row, tone: 'wait' as const, line: t('loop.ui.state.paused'), time: '' }
      : { row, tone: 'err' as const, line: t('session.state.error'), time: '' })),
    ...(approvals > 0 ? [{ row: { key: 'approvals' }, tone: 'wait' as const, line: text.bots(approvals), time: '', open: openNotices }] : []),
    ...(results > 0 ? [{ row: { key: 'results' }, tone: 'wait' as const, line: text.results(results), time: '', open: () => setReviewOpen(true) }] : []),
    ...groups.running.map((row) => {
      const words = rowWords(row, t, now);
      return { row, tone: 'run' as const, line: words.total > 0 ? `${words.done}/${words.total} ${words.line}` : words.line, time: words.time };
    }),
  ];
  if (rows.length === 0) return null;
  const tallies = [
    { tone: 'run' as const, word: t('dashboard.state.running'), count: counts.running },
    { tone: 'wait' as const, word: t('dashboard.state.check'), count: counts.check },
  ].filter(({ count }) => count > 0);
  const fold = () => { setFolded(!folded); keepPref(foldKey, folded ? '0' : '1'); };
  return (
    <section className="sidebar-now" aria-label={t('sidebar.now.title')} data-testid="sidebar-now">
      <button type="button" className="sidebar-now-head" aria-expanded={!folded} aria-controls={folded ? undefined : list} title={folded ? t('sidebar.now.unfold') : t('sidebar.now.fold')}
        aria-label={[t('sidebar.now.title'), ...tallies.map(({ word, count }) => `${word} ${count}`)].join(' · ')}
        data-testid="sidebar-now-fold" onClick={fold}>
        <Icon name={folded ? 'chevron-right' : 'chevron-down'} size={12} />
        <span className="sidebar-now-title">{t('sidebar.now.title')}</span>
        <span className="sidebar-now-counts">
          {tallies.map(({ tone, word, count }) => (
            <span key={tone} className={'tone-text-' + tone}><StatusGlyph tone={tone} size={11} /><span className="sidebar-now-word">{word}</span>{count}</span>
          ))}
        </span>
      </button>
      {!folded && (
        <div id={list} className="sidebar-now-rows">
          {rows.slice(0, most).map(({ row, tone, line, time, open }) => {
            if (open) {
              return (
                <button key={row.key} type="button" className="sidebar-now-row" data-testid="sidebar-now-row" data-key={row.key} title={line} onClick={open}>
                  <StatusGlyph tone={tone} size={13} />
                  <span className="sidebar-now-text"><span className="sidebar-now-line"><span className="sidebar-now-name">{line}</span></span></span>
                </button>
              );
            }
            const { pane, loop } = row;
            const title = pane?.title || loop?.title || '';
            const kind = kindOf(row, shell);
            const place = placeOf(row, shell);
            // A paused loop is gone on with on its own page; the other rows' work is in their pane.
            const loopPage = loop && (!pane || loop.state === 'paused');
            return (
              <button key={row.key} type="button" className="sidebar-now-row" data-testid="sidebar-now-row" data-key={row.key}
                title={[title, place, line].filter(Boolean).join('\n')} onClick={() => (loopPage ? openLoopDetail(loop.id, true) : pane && choose(pane.id))}>
                <StatusGlyph tone={tone} size={13} />
                <span className="sidebar-now-text">
                  <span className="sidebar-now-line">
                    <span className="sidebar-now-name">{title}</span>
                    {kind && <span className="sidebar-now-kind">{t(kind === 'loop' ? 'transcript.source.loop' : 'transcript.source.bot')}</span>}
                    {time && <span className="sidebar-now-time">{time}</span>}
                  </span>
                  <span className="sidebar-now-detail">
                    {tone === 'run' ? [place, line].filter(Boolean).join(' · ') : <><span className={'tone-text-' + tone}>{line}</span>{place && ' · ' + place}</>}
                  </span>
                </span>
              </button>
            );
          })}
          {rows.length > most && (
            <button type="button" className="sidebar-now-more" data-testid="sidebar-now-more" onClick={showDashboard}>{t('sidebar.now.more', { count: rows.length - most })}</button>
          )}
        </div>
      )}
    </section>
  );
});

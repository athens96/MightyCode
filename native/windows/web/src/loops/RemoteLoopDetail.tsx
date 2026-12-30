// MC-293: a connected computer's loop in the main area. The loop runs there (its bot, checks, judge, worktree and merge); this view
// shows its record as that computer last sent it and steers it through `remoteLoopAction`. Cards keep a uniform border on all four
// sides; status is a small round dot with its words.
import { useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { Icon } from '../icons/Icon';
import { StatusGlyph } from '../shell/parts';
import { LoopProposalsCard } from './LoopProposals';
import { closeLoopDetail } from './events';
import { isFinished, loopRowText, rowChip, sanitizeDisplayText } from './model';
import { remoteLoopVerbs, type RemoteLoopVerb } from './remote';
import type { LoopRecord, RemoteLoopGroup } from './types';
import { useNow } from './useNow';
import './loops.css';

/** The verbs that are a button in the header; a note and a proposal's answer have a card. */
type ButtonVerb = Exclude<RemoteLoopVerb, 'note' | 'proposal'>;

const verbKeys: Record<ButtonVerb, { label: string; help?: string; tone?: string }> = {
  pause: { label: 'loop.ui.action.pause', help: 'loop.ui.action.pauseHelp' },
  resume: { label: 'loop.ui.action.resume', help: 'loop.ui.action.resumeHelp', tone: 'primary' },
  stop: { label: 'loop.ui.action.stop', help: 'loop.ui.action.stopHelp', tone: 'danger' },
  merge: { label: 'loop.ui.detail.merge', tone: 'primary' },
  forget: { label: 'loop.ui.action.complete' },
};

const criterionTone: Record<string, string> = { passed: 'done', failed: 'err', pending: 'stop' };

export function RemoteLoopDetail({ loop, group }: { loop: LoopRecord; group: RemoteLoopGroup }) {
  const { t, bridge, store } = useServices();
  const [busy, setBusy] = useState<string | null>(null);
  const [said, setSaid] = useState<{ text: string; error: boolean } | null>(null);
  const [note, setNote] = useState('');
  const paneHere = useStoreSelector((state) => Boolean(loop.remotePaneId && state.snapshot?.sessions.some((s) => s.id === loop.remotePaneId)));
  const now = useNow(loop.state === 'running', 15_000);
  const chip = rowChip(loop, false, t);
  const text = loopRowText(loop, t, now);
  const safeTitle = sanitizeDisplayText(loop.title);
  const verbs = remoteLoopVerbs(loop, group.live);

  const act = async (verb: RemoteLoopVerb, body?: Record<string, unknown>) => {
    if (busy) return;
    setBusy(verb);
    setSaid(null);
    try {
      const answer = await bridge.call<{ merge?: { merged?: boolean; said?: string } }>('remoteLoopAction', {
        connectionId: group.connectionId, id: loop.id, verb, ...(body ? { body } : {}),
      });
      if (verb === 'note') setNote('');
      if (verb === 'merge') {
        const merge = answer?.merge;
        const words = merge?.merged ? t('loop.ui.remote.mergeDone', { host: group.hostName }) : (merge?.said ?? '');
        if (words) setSaid({ text: sanitizeDisplayText(words), error: merge?.merged !== true && !('resolving' in (merge ?? {})) });
      }
    } catch (failure) {
      setSaid({ text: failure instanceof Error ? failure.message : String(failure), error: true });
    } finally {
      setBusy(null);
    }
  };

  const openPane = () => {
    if (!loop.remotePaneId) return;
    closeLoopDetail();
    store.dispatch({ kind: 'choose', paneId: loop.remotePaneId });
    void bridge.call('selectSession', { id: loop.remotePaneId }).catch(() => {});
  };

  return (
    <section className="loop-detail" data-testid="remote-loop-detail" aria-label={safeTitle}>
      <header className="loop-detail-header">
        <div className="loop-detail-title-row">
          {loop.state === 'running' && group.live
            ? <StatusGlyph tone="run" size={14} />
            : <span className={'loop-dot tone-' + chip.tone} aria-hidden="true" />}
          <h2 className="loop-detail-title" title={safeTitle}>{safeTitle}</h2>
          <span className={'loop-state-chip tone-' + chip.tone} data-testid="remote-loop-state">{chip.label}</span>
          <span className="spacer" />
          <div className="loop-detail-actions">
            {verbs.filter((v): v is ButtonVerb => v !== 'note' && v !== 'proposal').map((verb) => (
              <button key={verb} type="button" className={'loop-btn' + (verbKeys[verb].tone ? ' ' + verbKeys[verb].tone : '')}
                data-testid={'remote-loop-' + verb} disabled={busy !== null}
                title={verbKeys[verb].help ? t(verbKeys[verb].help) : undefined} onClick={() => void act(verb)}>
                {t(verbKeys[verb].label)}
              </button>
            ))}
            {paneHere && (
              <button type="button" className="loop-btn" data-testid="remote-loop-view-pane" onClick={openPane}>
                {t('loop.ui.action.viewInPane')}
              </button>
            )}
            <button type="button" className="loop-btn ghost" data-testid="loop-detail-close"
              title={t('loop.ui.action.closeDetail')} aria-label={t('loop.ui.action.closeDetail')} onClick={closeLoopDetail}>
              <Icon name="x" size={14} weight={2} />
            </button>
          </div>
        </div>
      </header>
      <div className="loop-detail-body">
        <div className="loop-detail-container">
          <section className="loop-report-card remote-loop-where" data-testid="remote-loop-where">
            <div className="remote-loop-line">
              <span className={'loop-dot tone-' + (group.live ? 'done' : 'stop')} aria-hidden="true" />
              <span>{t('loop.ui.remote.runsThere', { host: group.hostName })}</span>
            </div>
            {!group.live && <div className="remote-loop-line muted" data-testid="remote-loop-disconnected">{t('loop.ui.remote.disconnected')}</div>}
            <div className="remote-loop-line muted" data-testid="remote-loop-summary">{sanitizeDisplayText(text.detail)} · {text.cost}</div>
            {said && (
              <div className={'remote-loop-line' + (said.error ? ' tone-text-err' : '')} role={said.error ? 'alert' : 'status'} data-testid="remote-loop-said">
                {said.text}
              </div>
            )}
          </section>
          <LoopProposalsCard
            loop={loop}
            disabled={busy !== null}
            answer={verbs.includes('proposal')
              ? (body) => bridge.call('remoteLoopAction', { connectionId: group.connectionId, id: loop.id, verb: 'proposal', body })
              : null}
          />
          <section className="loop-report-card">
            <div className="loop-report-card-head"><strong>{t('loop.ui.report.goalLabel')}</strong></div>
            <div className="remote-loop-goal">{sanitizeDisplayText(loop.goal)}</div>
          </section>
          <section className="loop-report-card" data-testid="remote-loop-criteria">
            <div className="loop-report-card-head"><strong>{t('loop.ui.report.criteriaTitle')}</strong></div>
            {loop.criteria.map((criterion) => (
              <div key={criterion.id} className="remote-loop-line">
                <span className={'loop-dot tone-' + (criterionTone[criterion.status] ?? 'stop')} aria-hidden="true" />
                <span>{sanitizeDisplayText(criterion.text)}</span>
              </div>
            ))}
          </section>
          {verbs.includes('note') && (
            <section className="loop-report-card" data-testid="remote-loop-note">
              <div className="loop-report-card-head"><strong>{t('loop.ui.notes.title')}</strong></div>
              <span className="remote-loop-line muted">{t('loop.ui.notes.hint')}</span>
              <textarea className="dialog-field" rows={2} value={note} placeholder={t('loop.ui.notes.placeholder')}
                onChange={(event) => setNote(event.target.value)} disabled={busy !== null} data-testid="remote-loop-note-text" />
              <div>
                <button type="button" className="loop-btn" disabled={busy !== null || note.trim() === ''}
                  data-testid="remote-loop-note-send" onClick={() => void act('note', { text: note.trim() })}>
                  {t('loop.ui.notes.send')}
                </button>
              </div>
            </section>
          )}
          {isFinished(loop) && loop.completedAt && <div className="remote-loop-line muted">{t('loop.ui.action.complete')}</div>}
        </div>
      </div>
    </section>
  );
}

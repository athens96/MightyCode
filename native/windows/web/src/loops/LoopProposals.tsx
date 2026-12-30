// MC-573: 개선 방향 제안. A better way another agent sees for the person's goal waits here for their word: do it, leave it, or have this
// loop take every later one by itself. Uniform borders; the state is a dot and a chip in the head.
import { useState } from 'react';
import { useServices } from '../app/context';
import { Icon } from '../icons/Icon';
import { safeExternalHttpUrl } from '../git/gitWorkbenchModel';
import { improvementChip, isFinished, judgeName, proposalChip, proposalStageWords, sanitizeDisplayText, waitingProposals } from './model';
import type { LoopProposal, LoopRecord } from './types';

/** What `loopProposalAnswer` takes beside the loop: one proposal's word, and whether the loop takes the later ones by itself. */
export type LoopProposalAnswer = { proposalId?: string; accept?: boolean; auto?: boolean };

const said = (failure: unknown) => (failure instanceof Error ? failure.message : String(failure));

/** The proposal in the person's words: why, what changes, the other ways and where it comes from. */
function ProposalFields({ proposal }: { proposal: LoopProposal }) {
  const { t, bridge } = useServices();
  const others = proposal.others ?? [];
  const sources = proposal.sources ?? [];
  return (
    <dl className="loop-point-fields">
      <dt>{t('loop.ui.propose.why')}</dt>
      <dd>{sanitizeDisplayText(proposal.why)}</dd>
      <dt>{t('loop.ui.propose.change')}</dt>
      <dd>{sanitizeDisplayText(proposal.change)}</dd>
      {others.length > 0 && (
        <>
          <dt>{t('loop.ui.propose.others')}</dt>
          <dd><ul className="loop-point-facts">{others.map((other, index) => <li key={index}>{sanitizeDisplayText(other)}</li>)}</ul></dd>
        </>
      )}
      {sources.length > 0 && (
        <>
          <dt>{t('loop.ui.propose.sources')}</dt>
          <dd>
            <ul className="loop-point-facts" data-testid="loop-proposal-sources">
              {sources.map((source, index) => {
                const url = source.url ? safeExternalHttpUrl(source.url) : null;
                const name = sanitizeDisplayText(source.name);
                return (
                  <li key={index}>
                    {url
                      ? <button type="button" className="link-button" title={url} onClick={() => void bridge.call('openUrl', { url }).catch(() => {})}>{name}</button>
                      : <strong>{name}</strong>}
                    {' — '}{sanitizeDisplayText(source.lesson)}
                  </li>
                );
              })}
            </ul>
          </dd>
        </>
      )}
    </dl>
  );
}

/** The loop's proposals; nothing for a loop that looks for none, or before it looked. `answer` null: this screen may only read them. */
export function LoopProposalsCard({ loop, disabled = false, answer }: {
  loop: LoopRecord;
  disabled?: boolean;
  answer: ((said: LoopProposalAnswer) => Promise<unknown>) | null;
}) {
  const { t } = useServices();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const proposals = loop.proposals;
  if (!proposals) return null;
  const waiting = waitingProposals(loop);
  const past = (proposals.items ?? []).filter((p) => !waiting.includes(p));
  const asks = proposals.asks ?? [];
  const auto = proposals.autoAccept === true;
  if (waiting.length === 0 && past.length === 0 && asks.length === 0 && !auto) return null;

  const off = disabled || busy;
  const send = async (body: LoopProposalAnswer) => {
    if (!answer) return;
    setBusy(true);
    setError(null);
    try {
      await answer(body);
    } catch (failure) {
      setError(said(failure));
    } finally {
      setBusy(false);
    }
  };
  // Who looked: beside the proposals it brought.
  const lookedBy = (proposal: LoopProposal) => {
    const ask = asks.find((a) => a.stage === proposal.stage && a.round === proposal.round && a.outcome === 'found');
    return ask?.agent ? t('loop.ui.propose.by', { agent: judgeName(ask.agent) }) : '';
  };

  return (
    <section className="loop-report-card" data-testid="loop-proposals">
      <div className="loop-report-card-head">
        {waiting.length > 0 && <span className="loop-dot tone-wait" aria-hidden="true" />}
        <Icon name="lightbulb" size={14} weight={1.9} className="loop-report-card-icon" />
        <h3 className="loop-report-card-title">{t('loop.ui.propose.title')}</h3>
        <span className="spacer" />
        {waiting.length > 0
          ? <span className="loop-state-chip tone-wait">{t('loop.ui.propose.chip.waiting')}</span>
          : auto && <span className="loop-state-chip tone-done">{t('loop.ui.propose.chip.auto')}</span>}
      </div>
      {waiting.length > 0 && <p className="loop-create-hint">{t('loop.ui.propose.intro')}</p>}
      {waiting.map((proposal) => (
        <article key={proposal.id} className="loop-proposal" data-testid="loop-proposal-waiting">
          <h4 className="loop-proposal-title">{sanitizeDisplayText(proposal.title)}</h4>
          <ProposalFields proposal={proposal} />
          <div className="loop-point-actions">
            {answer && (
              <>
                <button type="button" className="loop-btn primary" data-testid="loop-proposal-accept" disabled={off}
                  onClick={() => void send({ proposalId: proposal.id, accept: true })}>
                  {t('loop.ui.propose.accept')}
                </button>
                <button type="button" className="loop-btn" data-testid="loop-proposal-decline" disabled={off}
                  onClick={() => void send({ proposalId: proposal.id, accept: false })}>
                  {t('loop.ui.propose.decline')}
                </button>
              </>
            )}
            <span className="spacer" />
            <span className="loop-iteration-meta">{[proposalStageWords(proposal, t), lookedBy(proposal)].filter(Boolean).join(' · ')}</span>
          </div>
        </article>
      ))}
      {answer && waiting.length > 0 && (
        <div className="loop-point-actions">
          <button type="button" className="loop-btn" data-testid="loop-proposal-auto" disabled={off} onClick={() => void send({ auto: true })}>
            {t('loop.ui.propose.auto')}
          </button>
          <span className="loop-create-hint">{t('loop.ui.propose.autoHelp')}</span>
        </div>
      )}
      {answer && waiting.length === 0 && !isFinished(loop) && (
        <label className="loop-create-lens">
          <input type="checkbox" role="switch" data-testid="loop-proposal-auto-switch" checked={auto} disabled={off}
            onChange={(event) => void send({ auto: event.currentTarget.checked })} />
          <span>{t('loop.ui.propose.auto')}</span>
        </label>
      )}
      {error && <div className="loop-detail-error" role="alert">{error}</div>}
      {past.length > 0 && (
        <details className="loop-points-block" data-testid="loop-proposals-past">
          <summary>{t('loop.ui.propose.past', { count: past.length })}</summary>
          <ul className="loop-notes-list">
            {past.map((proposal) => {
              const chip = proposalChip(proposal, t);
              const done = (loop.improvements ?? []).find((i) => i.proposal === proposal.id);
              const came = done && improvementChip(done, t);
              return (
                <li key={proposal.id} className="loop-note-row">
                  <div className="loop-iteration-head">
                    <span className={'loop-dot tone-' + chip.tone} aria-hidden="true" />
                    <strong>{sanitizeDisplayText(proposal.title)}</strong>
                    <span className={'loop-state-chip tone-' + chip.tone}>{chip.label}</span>
                    {came && <span className={'loop-state-chip tone-' + came.tone} data-testid="loop-proposal-came">{came.label}</span>}
                    <span className="spacer" />
                    <span className="loop-iteration-meta">{proposalStageWords(proposal, t)}</span>
                  </div>
                  <ProposalFields proposal={proposal} />
                </li>
              );
            })}
          </ul>
        </details>
      )}
      {asks.filter((ask) => ask.outcome !== 'found').map((ask) => (
        <p key={ask.stage + ask.round} className="loop-create-hint" data-testid="loop-proposal-ask">
          {proposalStageWords(ask, t)} · {ask.outcome === 'nothing' ? t('loop.ui.propose.nothing') : t('loop.ui.propose.unavailable')}
          {ask.agent ? ` · ${judgeName(ask.agent)}` : ''}
          {ask.outcome !== 'nothing' && ask.reason ? `: ${sanitizeDisplayText(ask.reason)}` : ''}
        </p>
      ))}
    </section>
  );
}

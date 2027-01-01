import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from 'react';
import { flushSync } from 'react-dom';
import { Icon } from '../icons/Icon';
import { backgroundRowOpens } from '../mighty/background';
import { useServices } from '../app/context';
import { usePaneStoreSelector } from '../pane/shown';
import { composing } from '../composer/keys';
import { Markdown } from '../conversation/MarkdownView';
import { finishAnswer, startAnswer, useAnswering } from './answering';
import { decisionId, firstDecision, type Decision } from './decision';
import { cardKey, forwardIndex, restoreIndex } from './keys';
import * as draftOf from './questionnaire';
import { usePageOverlay } from '../shell/overlay';
import { PlanDocument, PlanRecordDetails } from './PlanDocument';
import { planFeedbackState } from './plan';
import { isMarked, yesNoEmphasis } from './terminalPrompt';
import { Pending } from '../pending/Pending';
import { usePendingAction, type ActionResult } from '../pending/usePending';
import type {
  AccountSwitchCard, AntigravityCard, BackgroundCard, Card, LoginCard, NextActionsCard, PermissionCard, PlanCard, PlanHistoryCard, QuestionnaireCard,
  RepoConfigCard, RepoConfigKind, StatusLineCard, TerminalPromptCard,
} from './types';

type Call = (method: string, args?: Record<string, unknown>) => Promise<unknown>;
/** An answer's bridge call: what it returned, or the failure (already on the cards' error line). */
type Reply = (method: string, args?: Record<string, unknown>) => Promise<{ ok: true; value: unknown } | { ok: false; message: string }>;

/** A pane's cards and the way to answer them: every answer is a host method (MainWindow.WebShell.Cards.cs). */
function usePaneCards(paneId: string, requireFresh: boolean) {
  const { bridge, store } = useServices();
  const cards = usePaneStoreSelector((state) => state.cards[paneId] ?? none);
  // The dashboard and Review can open an inactive pane. Its last cached card may have been answered elsewhere.
  const [read, setRead] = useState<'checking' | 'ready' | 'failed'>(requireFresh ? 'checking' : 'ready');
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setError(null);
  }, [paneId]);
  useEffect(() => {
    if (cards.length === 0) setError(null);
  }, [cards.length]);
  const call = useCallback<Call>(async (method, args = {}) => {
    setError(null);
    try {
      return await bridge.call(method, { paneId, ...args });
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
      return undefined;
    }
  }, [bridge, paneId]);
  const reply = useCallback<Reply>(async (method, args = {}) => {
    setError(null);
    try {
      return { ok: true, value: await bridge.call(method, { paneId, ...args }) };
    } catch (failure) {
      const message = failure instanceof Error ? failure.message : String(failure);
      setError(message);
      return { ok: false, message };
    }
  }, [bridge, paneId]);
  useEffect(() => {
    let cancelled = false;
    let pushed = false;
    let unsubscribed = false;
    const before = store.getState().cards[paneId];
    let unsubscribe: (() => void) | null = null;
    const stopListening = () => {
      if (unsubscribed) return;
      unsubscribed = true;
      unsubscribe?.();
    };
    unsubscribe = store.subscribe(() => {
      if (store.getState().cards[paneId] !== before) {
        pushed = true;
        if (requireFresh) setRead('ready');
        stopListening();
      }
    });
    bridge.call<Card[]>('cards', { paneId }).then((value) => {
      if (cancelled || pushed) return;
      if (value) store.dispatch({ kind: 'cards', paneId, cards: value });
      if (requireFresh) setRead(value ? 'ready' : 'failed');
    }, () => {
      if (requireFresh && !cancelled && !pushed) setRead('failed');
    }).finally(stopListening);
    return () => {
      cancelled = true;
      stopListening();
    };
  }, [bridge, store, paneId, requireFresh]);
  return { cards, call, reply, error, read };
}

const none: readonly Card[] = [];

interface RequestOnly {
  id?: string;
  current(): boolean;
  onGone(): void;
  summary(request: Decision, sending: boolean): ReactNode;
}

/**
 * The cards over the composer, in the WinUI order (MainWindow.Composer.cs): next actions, the plan history, background work,
 * the permission host (a plan, a question, a tool permission or the Antigravity card) and the web-open prompts.
 */
export const Cards = memo(function Cards({ paneId, hideBackground = false, requestOnly }: {
  paneId: string; hideBackground?: boolean; requestOnly?: RequestOnly;
}) {
  const { t, store } = useServices();
  const { cards, call, reply: send, error, read } = usePaneCards(paneId, !!requestOnly);
  const request = firstDecision(cards);
  // A cards push may precede the shell's updated counts. Do not put a different decision under the pointer.
  const id = request && decisionId(request);
  const key = request && JSON.stringify([paneId, request.kind, id]);
  const [pinned, setPinned] = useState<string>();
  const gone = requestOnly && read === 'ready' && (pinned ? pinned !== key : !!id && !!requestOnly.id && requestOnly.id !== id);
  useLayoutEffect(() => {
    if (gone) requestOnly.onGone();
    else if (requestOnly && read === 'ready' && !pinned && key) setPinned(key);
  }, [gone, requestOnly, read, pinned, key]);
  const pending = useAnswering(key);
  const sending = pending || (request?.kind === 'plan' && request.sending) || (request?.kind === 'antigravity' && request.busy);
  const active = useRef(false);
  useLayoutEffect(() => {
    active.current = true;
    return () => { active.current = false; };
  }, [key]);
  if (gone) return null;
  if (requestOnly && (read !== 'ready' || !request)) {
    return <div role="status" className="decision-message">{t(read === 'checking' ? 'myWork.checking' : 'myWork.desk.unavailable')}</div>;
  }
  // Read the store again at the point of dispatch. A push can precede React's next commit.
  const reply: Reply = request && key ? async (method, args) => {
    const blocked = { ok: false as const, message: t('myWork.desk.unavailable') };
    if (!active.current || sending || (requestOnly && !requestOnly.current()) || firstDecision(store.getState().cards[paneId]) !== request) return blocked;
    if (!startAnswer(key)) return blocked;
    try {
      const result = await send(method, args);
      // planAnswer returns null even when the host sets draft.error. Wait for
      // the request to disappear so a failed revision keeps its text and error.
      if (active.current && result.ok && result.value === true) requestOnly?.onGone();
      return result;
    } finally {
      finishAnswer(key);
    }
  } : send;
  // `hideBackground`: the Mighty view shows the background work in its progress panel, so the strip over the composer would repeat it.
  const shown = cards.filter((card) => card.kind !== 'login' && card.kind !== 'statusLine' && !(hideBackground && card.kind === 'background'));
  if (!shown.length && !error) return null;
  return (
    <div className="cards" data-testid="cards">
      {requestOnly && request && requestOnly.summary(request, sending)}
      {!requestOnly && cards.map((card) => {
        switch (card.kind) {
          case 'nextActions': return <NextActions key="next" paneId={paneId} card={card} call={call} />;
          case 'planHistory': return <PlanHistory key="history" card={card} />;
          case 'background': return hideBackground ? null : <Background key="background" card={card} call={call} />;
          case 'terminalPrompt': return <TerminalPrompt key={card.promptId} card={card} reply={send} />;
          case 'repoConfig': return <RepoConfig key={card.id} card={card} call={call} />;
          case 'accountSwitch': return <AccountSwitch key="accountSwitch" card={card} call={call} />;
          default: return null;
        }
      })}
      {request && (
        <KeyboardCard key={key}>
          {request.kind === 'permission' && <Permission summarized={!!requestOnly} key={request.requestId} card={request} reply={reply} locked={sending} />}
          {request.kind === 'questionnaire' && <Questionnaire paneId={paneId} key={JSON.stringify([paneId, request.requestId])} card={request} reply={reply} locked={sending} />}
          {request.kind === 'plan' && <Plan key={request.requestId} card={request} reply={reply} locked={sending} />}
          {request.kind === 'antigravity' && <Antigravity key={request.cardId} card={request} reply={reply} locked={sending} />}
        </KeyboardCard>
      )}
      {error && <div className="card-error" role="alert">{error}</div>}
    </div>
  );
});

/**
 * The permission host's keyboard (WaitCard, RestoreCardFocus): a press on the card's words or background puts the keyboard on
 * it (the chosen answer, else the first answer tile or the words of a question with nothing to pick, else the first button); the
 * arrows move between the card's answers and Enter on a single question's answer picks it and goes on to Next or Send (keys.ts).
 * When the card is drawn again (each pick redraws it, Next turns into Send) with the keyboard in it, it stays there, on the same
 * answer or the first one. Focus elsewhere is left alone, so a card arriving never takes the keyboard from the composer. Keys in
 * the card stay in the card: the window's shortcuts do not see them, and in a text box they are the text's.
 */
function KeyboardCard({ children }: { children: ReactNode }) {
  const host = useRef<HTMLDivElement>(null);
  const focused = useRef<string | null>(null);
  const inside = useRef(false);
  const answers = () => [...(host.current?.querySelectorAll<HTMLElement>('[data-answer]') ?? [])];
  const enabled = (element: HTMLElement) => !(element as HTMLButtonElement).disabled;
  const checked = (element: HTMLElement) => element.getAttribute('aria-checked') === 'true';
  const focusAt = (list: HTMLElement[], index: number) => {
    const element = list[index];
    if (!element) return;
    element.focus();
    focused.current = element.dataset.answer ?? null;
  };
  const restore = (previous: string | null) => {
    const list = answers();
    focusAt(list, restoreIndex(list.map((a) => a.dataset.answer ?? ''), list.map(enabled), previous, list.map(checked)));
  };

  // Any redraw of the card, the host's pushes and the card's own state alike: a focused answer that went away, turned
  // disabled or became another (Next into Send) gives the keyboard back to the card, never to the page.
  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const settle = () => {
      if (!inside.current) return;
      const active = document.activeElement as HTMLElement | null;
      if (active && active !== element && element.contains(active)) {
        if (active.dataset.answer === undefined || (enabled(active) && active.dataset.answer === focused.current)) return;
      } else if (active && active !== document.body) { inside.current = false; return; }
      restore(focused.current);
    };
    const observer = new MutationObserver(settle);
    observer.observe(element, { subtree: true, childList: true, attributes: true, attributeFilter: ['disabled', 'data-answer'] });
    return () => observer.disconnect();
  }, []);

  const keyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // Let the dialog handle Escape and cycle all controls on Tab, including buttons WebKit skips.
    if ((event.key === 'Escape' || event.key === 'Tab') && host.current?.closest('[role=dialog]')) return;
    event.stopPropagation();
    const target = event.target as HTMLElement;
    // Enter on a radio moves focus to Send. Its repeat must not trigger
    // the browser's default button click on the newly focused control.
    if (event.repeat && event.key === 'Enter' && target.closest('button')) {
      event.preventDefault();
      return;
    }
    if (!target.dataset.answer || target.tagName === 'TEXTAREA') return;
    const list = answers().filter(enabled);
    const action = cardKey(event.key, target.getAttribute('role'), list.indexOf(target), list.length, event.altKey || event.ctrlKey || event.metaKey);
    if (!action) return;
    event.preventDefault();
    if (action.kind === 'move') { focusAt(list, action.index); return; }
    flushSync(() => target.click());
    const all = answers();
    focusAt(all, forwardIndex(all.map((a) => a.dataset.answer ?? ''), all.map(enabled)));
  };

  // A press on the card that is not on one of its controls, and selects no words, puts the keyboard on the card.
  const click = (event: MouseEvent<HTMLDivElement>) => {
    const target = event.target as HTMLElement;
    if (target.closest('button, a, input, textarea, select, label, [role=dialog]')) return;
    if (window.getSelection()?.isCollapsed === false) return;
    inside.current = true;
    restore(null);
  };

  return (
    <div
      ref={host}
      className="card-host"
      onKeyDown={keyDown}
      onClick={click}
      onFocus={(event) => { inside.current = true; focused.current = (event.target as HTMLElement).dataset.answer ?? null; }}
      onBlur={(event) => { if (event.relatedTarget && !host.current?.contains(event.relatedTarget as Node)) inside.current = false; }}
    >
      {children}
    </div>
  );
}

function Badge({ children }: { children: ReactNode }) {
  return <span className="card-badge" aria-hidden="true">{children}</span>;
}

const NextActions = memo(function NextActions({ paneId, card, call }: { paneId: string; card: NextActionsCard; call: Call }) {
  const { store, t } = useServices();
  const fill = async (index: number) => {
    const text = await call('nextActionFill', { entryId: card.entryId, index });
    if (typeof text === 'string') store.dispatch({ kind: 'fill', paneId, text });
  };
  return (
    <div className="next-actions" data-card="nextActions" aria-label={t('pane.nextActions.label')}>
      <div className="next-actions-label">{t('pane.nextActions.label')}</div>
      {card.actions.map((label, index) => (
        <button type="button" key={index} className="next-action" title={t('tooltip.card.nextAction', { action: label })} onClick={() => void fill(index)}>
          <span>{label}</span><span className="next-action-arrow" aria-hidden="true">→</span>
        </button>
      ))}
    </div>
  );
});

function Fold({ open, label, onClick, children }: { open: boolean; label: string; onClick(): void; children: ReactNode }) {
  return (
    <button type="button" className="card-fold" title={label} aria-expanded={open} aria-label={label} onClick={onClick}>
      {children}<Icon name={open ? 'chevron-down' : 'chevron-right'} size={11} weight={2.4} className="card-chevron" />
    </button>
  );
}

const PlanHistory = memo(function PlanHistory({ card }: { card: PlanHistoryCard }) {
  const { t } = useServices();
  const [open, setOpen] = useState(false);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  const [documentId, setDocumentId] = useState<string | null>(null);
  const opened = card.records.find((record) => record.id === documentId);
  const latest = card.records[0];
  const toggle = (id: string) => setExpanded((now) => { const next = new Set(now); if (!next.delete(id)) next.add(id); return next; });
  return (
    <div className="card-strip" data-card="planHistory">
      <Fold open={open} label={t(open ? 'plan.history.hide' : 'plan.history.show')} onClick={() => setOpen(!open)}>
        <span className="card-strip-mark" aria-hidden="true">≡</span>
        <strong>{t('plan.history.title', { count: card.records.length })}</strong>
        {latest && <span className="card-strip-summary">{latest.outcomeTitle} · {latest.headline}</span>}
      </Fold>
      {open && (
        <div className="card-strip-list">
          {card.records.map((record) => {
            const shown = expanded.has(record.id);
            return (
              <div className="plan-record" key={record.id} data-plan-record={record.id}>
                <div className="plan-record-meta">
                  <Fold open={shown} label={t(shown ? 'plan.history.hide' : 'plan.history.show')} onClick={() => toggle(record.id)}>
                    <span className={'plan-pill tone-' + record.tone}>{record.outcomeTitle}</span>
                    <span className="plan-record-time">{record.time}</span>
                    <span className="card-strip-summary">{record.headline}</span>
                  </Fold>
                  <button type="button" className="card-icon-button" data-testid="plan-record-expand" aria-label={t('plan.card.expand')} title={t('plan.card.expand')}
                    onClick={() => setDocumentId(record.id)}><Icon name="maximize-2" size={13} weight={1.75} /></button>
                </div>
                <PlanRecordDetails record={record} expanded={shown} metadata={false} />
              </div>
            );
          })}
        </div>
      )}
      {opened && <PlanDocument title={t('plan.card.title') + ' · ' + opened.outcomeTitle} subtitle={opened.received} plan={opened.plan}
        onClose={() => setDocumentId(null)} />}
    </div>
  );
});

const Background = memo(function Background({ card, call }: { card: BackgroundCard; call: Call }) {
  const { t } = useServices();
  // The rows opened to their command and output lines, by task id: this card's own state, so opening one redraws only the strip.
  const [opened, setOpened] = useState<ReadonlySet<string>>(() => new Set());
  const flip = (id: string) => setOpened((current) => {
    const next = new Set(current);
    if (!next.delete(id)) next.add(id);
    return next;
  });
  return (
    <div className="card-strip" data-card="background">
      <div className="card-strip-line">
        <Fold open={card.open} label={t(card.open ? 'plan.background.hide' : 'plan.background.show')} onClick={() => void call('backgroundWork', { action: 'toggle' })}>
          <span className="card-strip-mark" aria-hidden="true"><Icon name="layers" size={14} weight={1.75} /></span>
          <strong>{t('plan.background.title')}</strong>
          <span className="card-strip-summary">{card.counts}</span>
        </Fold>
      </div>
      {card.open && (
        <div className="card-strip-list">
          {card.tasks.map((task, index) => {
            const opens = task.id !== undefined && backgroundRowOpens(task);
            const open = opens && opened.has(task.id!);
            const row = (
              <>
                <span className={'background-dot status-' + task.status} aria-hidden="true" />
                <span className="background-text">{task.text}</span>
                <span className="background-detail">{task.detail}</span>
                {opens && <Icon name={open ? 'chevron-down' : 'chevron-right'} size={10} weight={1.75} />}
                {open ? (
                  <span className="background-more" data-testid="background-more">
                    {task.command && <span className="background-command" data-testid="background-command">{task.command}</span>}
                    {(task.tailLines ?? []).map((line, at) => <span className="background-tail" key={at}>{line}</span>)}
                  </span>
                ) : task.tail && <span className="background-tail" data-testid="background-tail">{task.tail}</span>}
              </>
            );
            return opens ? (
              <div className="background-task opens" key={task.id ?? index} role="button" tabIndex={0} aria-expanded={open} title={task.text + ' · ' + task.detail}
                aria-description={t(open ? 'graph.block.collapse' : 'graph.block.expand')}
                onClick={(event) => { if (!window.getSelection()?.toString()) { event.stopPropagation(); flip(task.id!); } }}
                onKeyDown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); event.stopPropagation(); flip(task.id!); } }}>
                {row}
              </div>
            ) : (
              <div className="background-task" key={task.id ?? index} title={task.text + ' · ' + task.detail}>{row}</div>
            );
          })}
        </div>
      )}
    </div>
  );
});

/** A refusal the host answers with in words (a questionnaire or an Antigravity answer it did not take) is a failure too. */
function refused(result: Awaited<ReturnType<Reply>>, refusal: (words: string) => void): ActionResult {
  if (!result.ok) return result;
  if (typeof result.value === 'string') { refusal(result.value); return { ok: false, message: result.value }; }
  return { ok: true };
}

const Permission = memo(function Permission({ card, reply, locked = false, summarized }: { summarized?: boolean; card: PermissionCard; reply: Reply; locked?: boolean }) {
  const { t } = useServices();
  const [json, setJson] = useState(false);
  // The answer locks the card while its call runs (natural submit A3); the card goes when the host has it.
  const { state, running: local, run } = usePendingAction();
  const running = locked || local;
  const answer = (allow: boolean, always = false) => void run(() => reply('permissionAnswer', { requestId: card.requestId, allow, ...(always ? { always: true } : {}) }));
  return (
    <div className="wait-card" data-card="permission" data-request-id={card.requestId}>
      <div className="wait-card-title">
        <Badge><Icon name="hand" size={12} weight={2.2} fill /></Badge>
        <strong className="card-title">{card.title}</strong>
        <span className="card-tool">{card.tool}</span>
        {card.waiting && <span className="card-waiting">{card.waiting}</span>}
      </div>
      {card.headline && <div className="card-headline">{card.headline}</div>}
      <div className="card-details">
        {card.fields.map((field, index) => (
          <div className="card-field" key={index}>
            <div className="card-field-label">{field.label}</div>
            <div className={field.code ? 'card-field-code' : 'card-field-value'}>{field.value}</div>
          </div>
        ))}
        {card.summary && <div className="card-field-code">{card.summary}</div>}
        {!summarized && card.path && <div className="card-path">{card.path}</div>}
        {!summarized && card.reason && <div className="card-note">{card.reason}</div>}
        <button type="button" className="card-fold small" title={t('tooltip.card.rawJson')} aria-expanded={json} onClick={() => setJson(!json)}>
          <Icon name={json ? 'chevron-down' : 'chevron-right'} size={9} weight={2.6} className="card-chevron" />{card.rawJson}
        </button>
        {json && <pre className="card-json">{card.inputJson}</pre>}
      </div>
      {!summarized && card.cannotAllow && <div className="card-note">{card.cannotAllow}</div>}
      <div className="wait-card-footer">
        <span className="card-hint">{(!summarized || card.cannotAllow) && card.onceOnly}</span>
        <Pending state={state} showsFailure={false} />
        <button type="button" className="card-button" title={t('tooltip.card.permissionDeny')} data-answer="deny" disabled={running} onClick={() => answer(false)}>{card.deny}</button>
        {card.allowAlways && <button type="button" className="card-button" title={t('sandbox.network.alwaysHelp')} data-answer="always" disabled={running || !card.canAllow} onClick={() => answer(true, true)}>{card.allowAlways}</button>}
        <button type="button" className="card-button prominent" title={t('tooltip.card.permissionAllowOnce')} data-answer="allow" disabled={running || !card.canAllow} onClick={() => answer(true)}>{card.allowOnce}</button>
      </div>
    </div>
  );
});

/**
 * The question card (MainWindow.Questionnaire.cs, M/UserQuestionnaireCard.swift), one question at a time: a dot per question (up to
 * eight), the question's tiles (up to twelve, two a row where there is room) and its own-answer tile, or only the typed answer;
 * Cancel, Back and Next or Send answers. The host checks the answers.
 */
export const Questionnaire = memo(function Questionnaire({ paneId = '', card, reply, locked = false }: { paneId?: string; card: QuestionnaireCard; reply: Reply; locked?: boolean }) {
  const { t } = useServices();
  const key = JSON.stringify([paneId, card.requestId]);
  const [draft, setDraft] = useState(() => draftOf.savedDraft(key, card.questions));
  const { state, running, run } = usePendingAction();
  const sending = locked || running;
  const [error, setError] = useState<string | null>(null);
  const questions = card.questions;
  const total = questions.length;
  const step = Math.min(draft.step, total - 1);
  const question = questions[step];
  if (!question) return null;
  const last = step + 1 === total;
  const picks = draft.picks[step] ?? [];
  const custom = draft.custom[step] === true;
  // Another agent's question may offer nothing to pick (M/UserQuestionnaireCard.swift): no tiles, no "single or multiple" and no
  // own-answer tile, only the typed answer, open from the start and needed to go on.
  const choices = question.options.length > 0;
  const typed = draftOf.typing(draft, questions, step);
  const change = (next: draftOf.QuestionDraft) => { setError(null); setDraft(next); draftOf.savedDraft(key, questions, next); };
  const count = questions.filter((_, i) => draftOf.answered(draft, questions, i)).length;
  const submit = (partial = false) => run(async () => {
    const result = refused(await reply('questionnaireAnswer', { requestId: card.requestId, answers: draftOf.answers(draft, questions), ...(partial ? { partial } : {}) }), setError);
    if (result.ok) draftOf.savedDraft(key, questions, null);
    return result;
  });
  const forward = () => (last ? void submit() : change(draftOf.next(draft, questions)));
  const enabled = !sending && (last ? draftOf.canSubmit(draft, questions) : draftOf.answered(draft, questions, step));
  return (
    <div className="wait-card" data-card="questionnaire" data-request-id={card.requestId}>
      <div className="wait-card-title question-head">
        <Badge>?</Badge>
        <strong className="card-title">{t('phone.questionnaire.title')}</strong>
        <span className="card-waiting">{total > 1 ? t('phone.questionnaire.progress', { current: step + 1, total }) : t('questionnaire.oneQuestion')}</span>
        {total > 1 && (
          <span className="question-dots">
            {questions.map((_, index) => (
              <button
                type="button"
                key={index}
                data-answer={'step-' + index}
                className={'question-dot' + (index === step ? ' now' : draftOf.answered(draft, questions, index) ? ' done' : '')}
                title={t('phone.questionnaire.jump', { index: index + 1 })}
                aria-label={t('phone.questionnaire.jump', { index: index + 1 })}
                disabled={sending || !card.allowPartial && !draftOf.canJump(draft, questions, index)}
                onClick={() => change(card.allowPartial ? { ...draft, step: index } : draftOf.jump(draft, questions, index))}
              >{index + 1}</button>
            ))}
          </span>
        )}
        <span className="card-spacer" />
        {card.count > 1 && <span className="card-waiting">{t('phone.questionnaire.waiting', { count: card.count })}</span>}
      </div>
      <div className="question-section">
        <div className="question-kind">
          <span className="question-header">{question.header}</span>
          {choices && <span className="card-waiting">{t(question.multiSelect ? 'phone.questionnaire.multiple' : 'phone.questionnaire.single')}</span>}
        </div>
        <div className="question-text">{question.question}</div>
        {choices && (
          <div className="question-choices" role={question.multiSelect ? 'group' : 'radiogroup'}>
            {question.options.map((option, index) => {
              const on = picks.includes(option.label);
              return (
                <button
                  type="button"
                  key={option.label}
                  role={question.multiSelect ? 'checkbox' : 'radio'}
                  aria-checked={on}
                  data-answer={`option-${step}-${index}`}
                  data-option={index}
                  className={'question-choice' + (on ? ' on' : '')}
                  title={option.description ? option.label + ' — ' + option.description : option.label}
                  disabled={sending}
                  onClick={() => change(draftOf.pick(draft, question, option.label))}
                >
                  <span className="question-mark" aria-hidden="true">{question.multiSelect ? (on ? '☑' : '☐') : on ? '◉' : '○'}</span>
                  <span className="question-words"><strong>{['recommended', t('phone.questionnaire.recommended').toLowerCase()].includes(/[（(]([^()（）]+)[）)]$/.exec(option.label)?.[1]?.toLowerCase() ?? '') && '★ '}{option.label}</strong>{option.description && <span>{option.description}</span>}</span>
                </button>
              );
            })}
            <button
              type="button"
              role={question.multiSelect ? 'checkbox' : 'radio'}
              aria-checked={custom}
              data-answer={'custom-' + step}
              className={'question-choice' + (custom ? ' on' : '')}
              title={t('phone.questionnaire.customHint')}
              disabled={sending}
              onClick={() => change(draftOf.toggleCustom(draft, question))}
            >
              <span className="question-mark" aria-hidden="true">{question.multiSelect ? (custom ? '☑' : '☐') : custom ? '◉' : '○'}</span>
              <span className="question-words"><strong>{t('phone.questionnaire.custom')}</strong></span>
            </button>
          </div>
        )}
        {typed && (
          <textarea
            className="card-text"
            data-testid="questionnaire-custom-text"
            // With nothing to pick the words are the step's answer, where the card's keyboard goes (keys.ts restoreIndex).
            data-answer={choices ? undefined : 'typed-' + step}
            value={draft.text[step] ?? ''}
            maxLength={8192}
            placeholder={t('phone.questionnaire.customPlaceholder')}
            aria-label={t('phone.questionnaire.customLabel', { header: question.header })}
            aria-required={choices ? undefined : true}
            disabled={sending}
            onChange={(event) => change(draftOf.setText(draft, event.target.value))}
          />
        )}
      </div>
      {error && <div className="card-error" role="alert">{error}</div>}
      <div className="wait-card-footer">
        <span className="card-hint">{t(last ? 'phone.questionnaire.hintSubmit' : 'phone.questionnaire.hintNext')}</span>
        <Pending state={state} showsFailure={false} />
        <button type="button" className="card-button" title={t('tooltip.card.questionCancel')} data-answer="cancel" disabled={sending} onClick={() => void run(async () => {
          const result = await reply('permissionAnswer', { requestId: card.requestId, allow: false });
          if (result.ok) draftOf.savedDraft(key, questions, null);
          return result;
        })}>{t('phone.questionnaire.cancel')}</button>
        {card.allowPartial && count > 0 && count < total && <button type="button" className="card-button" disabled={sending} onClick={() => void submit(true)}>{t('phone.questionnaire.partial', { count, total })}</button>}
        {step > 0 && <button type="button" className="card-button" title={t('tooltip.card.questionBack')} data-answer="back" disabled={sending} onClick={() => change(draftOf.back(draft))}>{t('phone.questionnaire.back')}</button>}
        <button type="button" className="card-button prominent" title={t(last ? 'tooltip.card.questionSubmit' : 'tooltip.card.questionNext')} data-answer={last ? 'submit' : 'next'} disabled={!enabled} onClick={forward}>
          {t(last ? 'phone.questionnaire.submit' : 'phone.questionnaire.next')}
        </button>
      </div>
    </div>
  );
});

const Plan = memo(function Plan({ card, reply, locked = false }: { card: PlanCard; reply: Reply; locked?: boolean }) {
  const { t } = useServices();
  const { running, run } = usePendingAction();
  // The host's own flag (the decision on its way) and this card's call, one wait.
  const sending = locked || card.sending || running;
  const [revising, setRevising] = useState(false);
  const [feedback, setFeedback] = useState('');
  const feedbackState = planFeedbackState(feedback);
  const [full, setFull] = useState(false);
  const answers = useRef<HTMLDivElement>(null);
  const measure = useRef<HTMLDivElement>(null);
  const [oneLine, setOneLine] = useState(true);
  useLayoutEffect(() => {
    const row = answers.current, ideal = measure.current;
    if (!row || !ideal) return;
    const fit = () => setOneLine(ideal.scrollWidth <= row.clientWidth + 0.5);
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(row);
    return () => observer.disconnect();
  }, []);
  const answer = (decision: string) => {
    if (decision === 'revise' && feedbackState !== 'valid') return;
    void run(() => reply('planAnswer', { requestId: card.requestId, decision, feedback: decision === 'revise' ? feedback : undefined }));
  };
  const tile = (key: string, decision: string | null, tip: string, accent = false) => (
    <button
      type="button"
      key={key}
      className={'card-button' + (accent ? ' accent' : '')}
      title={tip}
      data-answer={'plan-' + (decision ?? 'revise-open')}
      disabled={sending || (decision === null && revising)}
      onClick={() => (decision ? answer(decision) : setRevising(true))}
    >{t(key)}</button>
  );
  return (
    <div className="wait-card" data-card="plan" data-request-id={card.requestId}>
      <div className="wait-card-title">
        <Badge><Icon name="clipboard-list" size={13} weight={2.4} /></Badge>
        <strong className="card-title">{t('plan.card.title')}</strong>
        <span className="card-waiting">{card.received}</span>
        <span className="card-spacer" />
        {card.count > 1 && <span className="card-waiting">{t('phone.questionnaire.waiting', { count: card.count })}</span>}
        {!card.actionsOnly && <button type="button" className="card-button with-icon" title={t('plan.card.expand')} data-answer="plan-expand" onClick={() => setFull(true)}><Icon name="maximize-2" size={13} weight={2} />{t('plan.card.expand')}</button>}
      </div>
      {!card.actionsOnly && <div className="plan-document" data-testid="plan-text"><Markdown text={card.plan} /></div>}
      {revising && (
        <div className="plan-revise">
          <textarea className="card-text" value={feedback} placeholder={t('plan.card.revisePlaceholder')} aria-label={t('plan.card.revisePlaceholder')} disabled={sending} autoFocus onChange={(event) => setFeedback(event.target.value)} />
          {feedbackState === 'tooLong' && <div className="card-error" data-testid="plan-revise-too-long" role="alert">{t('plan.error.feedbackTooLong')}</div>}
          <div className="plan-revise-actions">
            <button type="button" className="card-button" title={t('tooltip.card.planReviseClose')} data-answer="plan-revise-close" disabled={sending} onClick={() => setRevising(false)}>{t('plan.card.reviseClose')}</button>
            <button type="button" className="card-button prominent" title={t('tooltip.card.planReviseSend')} data-answer="plan-revise-send" disabled={sending || feedbackState !== 'valid'} onClick={() => answer('revise')}>{t('plan.card.reviseSend')}</button>
          </div>
        </div>
      )}
      {card.error && <div className="card-error" role="alert">{card.error}</div>}
      {/* M/PlanApprovalCard.swift PlanActions (ViewThatFits): the hint, then the four answers at the right, on one line where all of
          it fits at its own width; else no hint, Cancel and Revise on one row and the two approvals under them, both at the right. */}
      <div className={'plan-answers' + (oneLine ? '' : ' stacked')} ref={answers}>
        <div className="plan-answers-measure" ref={measure} aria-hidden="true">
          <span className="card-hint">{t('plan.card.hint')}</span>
          {['plan.card.cancel', 'plan.card.revise', 'plan.card.approveConfirm', 'plan.card.approveAuto'].map((key) => <span key={key} className="card-button">{t(key)}</span>)}
        </div>
        {oneLine && <span className="card-hint-row"><Pending busy={sending} /><span className="card-hint">{t('plan.card.hint')}</span></span>}
        <span className="plan-answers-row">
          {!oneLine && <Pending busy={sending} />}
          {tile('plan.card.cancel', 'cancel', t('tooltip.card.planCancel'))}
          {tile('plan.card.revise', null, t('tooltip.card.planRevise'))}
        </span>
        <span className="plan-answers-row">
          {tile('plan.card.approveConfirm', 'approveConfirm', t('tooltip.card.planApproveConfirm'))}
          {tile('plan.card.approveAuto', 'approveAuto', t('tooltip.card.planApproveAuto'), true)}
        </span>
      </div>
      {full && <PlanDocument title={t('plan.card.title')} subtitle={card.received} plan={card.plan} onClose={() => setFull(false)} />}
    </div>
  );
});

const Antigravity = memo(function Antigravity({ card, reply, locked = false }: { card: AntigravityCard; reply: Reply; locked?: boolean }) {
  const { t } = useServices();
  const [reason, setReason] = useState<string | null>(null);
  const { running, run } = usePendingAction();
  const busy = locked || card.busy || running;
  const answer = (decision: string) => run(async () => {
    setReason(null);
    return refused(await reply('antigravityAnswer', { cardId: card.cardId, decision }), setReason);
  });
  const shown = reason ?? card.reason;
  return (
    <div className="wait-card" data-card="antigravity">
      <div className="wait-card-title"><Badge><Icon name="hand" size={12} weight={2.2} fill /></Badge><strong className="card-title">{t('antigravity.permission.title')}</strong></div>
      <div className="card-hint">{t('antigravity.permission.subtitle')}</div>
      <div className="card-details">
        {card.actions.map((action, index) => (
          <div className="card-field" key={index}>
            <div className="card-field-label">{action.heading}</div>
            {action.target && <div className={action.code ? 'card-field-code' : 'card-field-strong'}>{action.target}</div>}
            {action.rule ? <div className="card-rule">{action.rule}</div> : <div className="card-wait-note">{t('antigravity.permission.noRule')}</div>}
            {action.onceOnly && <div className="card-wait-note">{action.onceOnly}</div>}
          </div>
        ))}
      </div>
      {shown && <div className="card-error" role="alert">{shown}</div>}
      <div className="wait-card-footer">
        <span className="card-hint">{t('antigravity.permission.scopeNote')}</span>
        <Pending busy={busy} />
        <button type="button" className="card-button" title={t('tooltip.card.permissionDeny')} data-answer="deny" disabled={busy} onClick={() => void answer('Deny')}>{t('antigravity.permission.deny')}</button>
        <button type="button" className="card-button" data-answer="always" title={card.alwaysTip} disabled={busy || !card.canAllowAlways} onClick={() => void answer('Always')}>{t('antigravity.permission.allowAlways')}</button>
        <button type="button" className="card-button prominent" title={t('tooltip.card.permissionAllowOnce')} data-answer="once" disabled={busy || !card.canAllow} onClick={() => void answer('Once')}>{t('permission.allowOnce')}</button>
      </div>
    </div>
  );
});

/** The card of a command waiting for input: its question as the terminal shows it, and the answers its kind takes; the answer is typed into the terminal. */
const TerminalPrompt = memo(function TerminalPrompt({ card, reply }: { card: TerminalPromptCard; reply: Reply }) {
  const { t } = useServices();
  const [text, setText] = useState('');
  const [sending, setSending] = useState(false);
  const sendingRef = useRef(false);
  const answer = (name: string, line?: string) => {
    if (sendingRef.current) return;
    sendingRef.current = true;
    setSending(true);
    void reply('terminalPromptAnswer', { promptId: card.promptId, answer: name, text: line }).finally(() => {
      sendingRef.current = false;
      setSending(false);
    });
  };
  const send = () => {
    if (text === '' || sendingRef.current) return;
    const typed = text;
    setText(''); // a secret never stays in the field
    answer('text', typed);
  };
  const emphasis = yesNoEmphasis(card.defaultYes);
  const word = (key: string, isDefault: boolean) => (isDefault ? t(key) + ' (' + t('terminalPrompt.default') + ')' : t(key));
  return (
    <div className="terminal-prompt" data-card="terminalPrompt">
      <div className="terminal-prompt-title">
        <span className="web-open-mark" aria-hidden="true">▣</span>
        <strong>{t('terminalPrompt.title')}</strong>
        <button type="button" className="card-button small" title={t('tooltip.card.showTerminal')} onClick={() => void reply('terminalPromptShow', {})}>{t('terminalPrompt.showTerminal')}</button>
      </div>
      <div className="terminal-prompt-text">{card.text}</div>
      {card.input === 'choice' && (
        <div className="terminal-prompt-options">
          {card.options.map((option, index) => <div key={index} className={isMarked(option) ? 'marked' : undefined}>{option}</div>)}
        </div>
      )}
      <div className="wait-card-footer">
        {card.input === 'yesNo' && (
          <>
            <button type="button" className={'card-button small' + (emphasis.noAccent ? ' accent' : '')} data-answer="no" disabled={sending} onClick={() => answer('no')}>{word('terminalPrompt.no', emphasis.noDefault)}</button>
            <button type="button" className={'card-button small' + (emphasis.yesAccent ? ' accent' : '')} data-answer="yes" disabled={sending} onClick={() => answer('yes')}>{word('terminalPrompt.yes', emphasis.yesDefault)}</button>
          </>
        )}
        {(card.input === 'secret' || card.input === 'text') && (
          <>
            <input
              type={card.input === 'secret' ? 'password' : 'text'} autoComplete="off" spellCheck={false} maxLength={4096} value={text} disabled={sending}
              placeholder={t(card.input === 'secret' ? 'terminalPrompt.secretPlaceholder' : 'terminalPrompt.textPlaceholder')}
              aria-label={t(card.input === 'secret' ? 'terminalPrompt.secretPlaceholder' : 'terminalPrompt.textPlaceholder')}
              onChange={(event) => setText(event.target.value)}
              onKeyDown={(event) => { if (event.key === 'Enter' && !composing(event)) { event.preventDefault(); send(); } }}
            />
            {card.input === 'text' && <button type="button" className="card-button small" title={t('tooltip.card.terminalEnter')} disabled={sending} onClick={() => answer('enter')}>{t('terminalPrompt.enterOnly')}</button>}
            <button type="button" className="card-button small accent" title={t('tooltip.card.terminalSend')} disabled={sending || text === ''} onClick={send}>{t('terminalPrompt.send')}</button>
          </>
        )}
        {card.input === 'choice' && (
          <>
            <button type="button" className="card-button small" disabled={sending} onClick={() => answer('up')}>{t('terminalPrompt.up')}</button>
            <button type="button" className="card-button small" disabled={sending} onClick={() => answer('down')}>{t('terminalPrompt.down')}</button>
            <button type="button" className="card-button small accent" disabled={sending} onClick={() => answer('enter')}>{t('terminalPrompt.select')}</button>
          </>
        )}
      </div>
      <span className="card-hint">{t('terminalPrompt.help')}</span>
    </div>
  );
});

/**
 * MC-426: Claude Code stopped before going on with a conversation another sign-in began. Nothing goes until the person picks a way
 * on: the same conversation on the current sign-in (`--allow-account-switch`) or a copy (`--fork-session`).
 */
export const AccountSwitch = memo(function AccountSwitch({ card, call }: { card: AccountSwitchCard; call: Call }) {
  const { t } = useServices();
  const [sending, setSending] = useState(false);
  const act = (action: 'continue' | 'fork' | 'dismiss') => {
    setSending(true);
    void call('accountSwitchAction', { action }).finally(() => setSending(false));
  };
  return (
    <div className="login-card" data-card="accountSwitch">
      <div className="login-words" role="status">
        <div className="login-title">{card.title}</div>
        {card.lines.map((line, index) => <div key={index} className="login-line tone-ink2">{line}</div>)}
        {card.note && <div className="login-line tone-wait">{card.note}</div>}
      </div>
      <div className="login-buttons">
        <button type="button" className="card-button prominent" disabled={sending} title={t('accountSwitch.continueHelp')}
          onClick={() => act('continue')}>{t('accountSwitch.continue')}</button>
        <button type="button" className="card-button" disabled={sending} title={t('accountSwitch.forkHelp')}
          onClick={() => act('fork')}>{t('accountSwitch.fork')}</button>
        <button type="button" className="card-icon-button login-dismiss" disabled={sending} title={t('accountSwitch.dismiss')}
          aria-label={t('accountSwitch.dismiss')} onClick={() => act('dismiss')}>×</button>
      </div>
    </div>
  );
});

const repoConfigKinds: Record<RepoConfigKind, string> = {
  hook: 'repoConfig.kind.hook', server: 'repoConfig.kind.server', helper: 'repoConfig.kind.helper', env: 'repoConfig.kind.env',
  plugin: 'repoConfig.kind.plugin', marketplace: 'repoConfig.kind.marketplace', skill: 'repoConfig.kind.skill', rules: 'repoConfig.kind.rules',
  setting: 'repoConfig.kind.setting', unreadable: 'repoConfig.kind.unreadable',
};

/**
 * MC-592: the run waits here until the person says whether the folder's own hooks, servers and commands may run, by which
 * agent and on which machine (MC-599). The card never takes
 * the keyboard, and the answer that runs them is neither first nor the marked one, so Enter alone never allows them.
 */
export const RepoConfig = memo(function RepoConfig({ card, call }: { card: RepoConfigCard; call: Call }) {
  const { t } = useServices();
  const [sending, setSending] = useState(false);
  const title = t(card.changed ? 'repoConfig.titleChanged' : 'repoConfig.title');
  const { agent, host } = card;
  const claude = card.provider === 'claude';
  const detail = host ? t('repoConfig.detailRemote', { agent, host }) : claude ? t('repoConfig.detail') : t('repoConfig.detailAgent', { agent });
  const note = !card.canLeaveOut ? t('repoConfig.cannotLeaveOut', { agent }) : claude ? t('repoConfig.leaveOutNote') : t('repoConfig.leaveOutNoteAgent', { agent });
  const answer = (allow: boolean) => {
    setSending(true);
    void call('repoConfigAnswer', { id: card.id, allow }).finally(() => setSending(false));
  };
  return (
    <section className="repo-card" data-card="repoConfig" aria-label={title}>
      <div role="status">
        <div className="login-title">{title}</div>
        <div className="repo-card-place">
          <span className="repo-card-chip">{card.agent}</span>
          {card.host && <span className="repo-card-chip" dir="ltr">{card.host}</span>}
          <span className="card-path card-rule">{card.folder}</span>
        </div>
        <div className="login-line">{detail}</div>
      </div>
      <div className="repo-card-list" tabIndex={0} role="group" aria-label={title}>
        {card.sources.map((source, index) => (
          <div key={index} className="repo-card-source">
            <div className="repo-card-file">
              <span className="card-rule" dir="ltr">{source.path}</span>
              <span className={source.allowed ? 'repo-card-status' : 'repo-card-status unseen'}>
                {t(source.allowed ? 'repoConfig.status.allowed' : card.changed ? 'repoConfig.status.changed' : 'repoConfig.status.new')}
              </span>
            </div>
            {source.items.map((item, at) => (
              <div key={at} className="card-field">
                <span className="card-field-label">{t(repoConfigKinds[item.kind])}{item.name && <> · <bdi>{item.name}</bdi></>}</span>
                {item.detail && <pre className="card-field-code" dir="ltr">{item.detail}</pre>}
                {item.hidden.length > 0 && <span className="card-note">{t('repoConfig.hidden', { names: item.hidden.join(', ') })}</span>}
              </div>
            ))}
          </div>
        ))}
      </div>
      {!card.canAllow && <div className="card-note">{t('repoConfig.cannotAllow')}</div>}
      {(card.canAllow || !card.canLeaveOut) && <div className="card-note">{note}</div>}
      <div className="login-buttons">
        <button type="button" className="card-button" disabled={sending} onClick={() => answer(false)}>
          {t(card.canLeaveOut ? 'repoConfig.leaveOut' : 'repoConfig.doNotRun')}</button>
        <button type="button" className="card-button" disabled={sending || !card.canAllow} onClick={() => answer(true)}>{t('repoConfig.allow')}</button>
      </div>
    </section>
  );
});

const loginLabels: Record<string, string> = { login: 'loginRecovery.loginButton', cancel: 'loginRecovery.cancel', terminal: 'loginRecovery.terminalButton', resend: 'loginRecovery.resendButton' };

const Login = memo(function Login({ card, call }: { card: LoginCard; call: Call }) {
  const { t } = useServices();
  const [code, setCode] = useState('');
  const [expanded, setExpanded] = useState(false);
  const toggle = useRef<HTMLButtonElement>(null);
  const extras = card.buttons.filter(button => button === 'terminal' || button === 'resend');
  const showLink = !!card.url && !card.asksForCode;
  const act = (action: string) => {
    setExpanded(false);
    void call('loginAction', { action });
  };
  const submit = () => {
    if (!code.trim()) return;
    void call('loginAction', { action: 'code', code });
    setCode('');
  };
  const link = <button type="button" className={'card-button' + (showLink ? ' prominent' : '')}
    title={t('loginRecovery.openLink')} onClick={() => act('openLink')}>{t('loginRecovery.link')}</button>;
  return (
    <div className="login-card" data-card="login" onKeyDown={event => {
      if (expanded && event.key === 'Escape') {
        event.stopPropagation();
        setExpanded(false);
        toggle.current?.focus();
      }
    }}>
      <div className="login-words" role="status">
        <div className="login-title">{card.title}</div>
        {card.lines.map((line, index) => (
          <div key={index} className={'login-line tone-' + line.tone}><Pending busy={line.busy} showsLabel={false} />{line.text}</div>
        ))}
      </div>
      {card.asksForCode && (
        <div className="login-code">
          <input type="password" autoComplete="off" maxLength={4096} value={code} placeholder={t('loginRecovery.codePlaceholder')}
            aria-label={t('loginRecovery.codePlaceholder')} title={t('loginRecovery.codePrompt')} onChange={event => setCode(event.target.value)}
            onKeyDown={event => {
              if (event.key === 'Enter' && !composing(event)) {
                event.preventDefault();
                event.stopPropagation();
                submit();
              }
            }} />
          <button type="button" className="card-button prominent" disabled={!code.trim()} onClick={submit}>{t('loginRecovery.codeSubmit')}</button>
        </div>
      )}
      <div className="login-buttons">
        {card.buttons.includes('login') && card.loginEnabled &&
          <button type="button" className="card-button prominent" onClick={() => act('login')}>{t('loginRecovery.loginButton')}</button>}
        {showLink && link}
        {card.buttons.includes('cancel') &&
          <button type="button" className="card-button" onClick={() => act('cancel')}>{t('loginRecovery.cancel')}</button>}
        {(extras.length > 0 || (card.asksForCode && card.url)) &&
          <button type="button" className="card-icon-button" ref={toggle} aria-expanded={expanded}
            title={t('composer.more')} aria-label={t('composer.more')} onClick={() => setExpanded(!expanded)}>•••</button>}
        <button type="button" className="card-icon-button login-dismiss" title={t('loginRecovery.dismiss')} aria-label={t('loginRecovery.dismiss')} onClick={() => act('dismiss')}>×</button>
      </div>
      {expanded && <div className="login-options">
        {card.url && card.asksForCode && link}
        {extras.map(button => (
          <button type="button" key={button} className="card-button" title={button === 'resend' ? t('loginRecovery.resendHelp') : undefined}
            onClick={() => act(button)}>{t(loginLabels[button] ?? button)}</button>
        ))}
      </div>}
    </div>
  );
});

/** The status line (StatusLine.cs): the trust question a workspace's command asks first, then at most six coloured rows. */
const StatusLine = memo(function StatusLine({ card, call }: { card: StatusLineCard; call: Call }) {
  const { t } = useServices();
  return (
    <div className="status-line" data-card="statusLine" aria-label={card.label} title={card.tip}>
      {card.trust && (
        <div className="status-trust">
          <div className="status-trust-question"><span aria-hidden="true">›_</span>{card.trust.prompt}</div>
          <div className="status-trust-command">{card.trust.command}</div>
          <div className="status-trust-answers">
            <button type="button" className="card-button small" title={t('tooltip.card.statusLineAllow')} onClick={() => void call('statusLineTrust', { allow: true })}>{card.trust.allow}</button>
            <button type="button" className="card-button small" title={t('tooltip.card.statusLineDeny')} onClick={() => void call('statusLineTrust', { allow: false })}>{card.trust.deny}</button>
            <span className="status-trust-note">{card.trust.note}</span>
          </div>
        </div>
      )}
      {card.lines.map((line, index) => (
        <div className="status-row" key={index}>
          {line.map((segment, at) => (
            <span
              key={at}
              style={{
                color: segment.color ?? (segment.ink === 'ink2' ? 'var(--ink2)' : segment.dim ? 'var(--ink)' : undefined),
                opacity: segment.dim ? 150 / 255 : undefined,
                fontWeight: segment.bold ? 600 : undefined,
                fontStyle: segment.italic ? 'italic' : undefined,
                textDecoration: segment.underline ? 'underline' : undefined,
              }}
            >{segment.text}</span>
          ))}
        </div>
      ))}
      {card.error && <div className="status-row status-error"><span aria-hidden="true">⚠ </span>{card.error}</div>}
    </div>
  );
});

/** Sign-in recovery above the composer and the status line below its toolbar. */
export const ComposerCard = memo(function ComposerCard({ paneId, kind }: { paneId: string; kind: 'login' | 'statusLine' }) {
  const { bridge } = useServices();
  const card = usePaneStoreSelector((state) => state.cards[paneId]?.find((item) => item.kind === kind));
  const call = useCallback<Call>(async (method, args = {}) => {
    try {
      return await bridge.call(method, { paneId, ...args });
    } catch {
      return undefined;
    }
  }, [bridge, paneId]);
  if (card?.kind === 'login') return <Login key={JSON.stringify([paneId, card.title, card.buttons, card.asksForCode])} card={card} call={call} />;
  if (card?.kind === 'statusLine') return <StatusLine card={card} call={call} />;
  return null;
});

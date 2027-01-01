import { useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { PaneShownContext } from '../pane/shown';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import type { RunSession } from '../store/models';
import type { ViewChoice } from '../store/store';
import { shownInMighty } from '../pending/requests';
import { nodeId, RequestStep } from './layout';
import { newestRequestRun } from './notice';
import { Diagram, type Aim, type DiagramMemory } from './Diagram';
import { Timeline } from './Timeline';
import { emptyMighty } from './types';
import { Icon } from '../icons/Icon';
import { ReadAloudBar } from '../composer/ReadAloudBar';
import { releasePaneResources, watchStorePaneCleanup } from '../pictures/paneCleanup';

/** The view the pane is saved in (MightyTimeline.Mode): an unknown word (the retired 파이프라인's "structure" too) is the diagram. */
export const presentationOf = (session: RunSession) => (session.graphViewMode === 'timeline' ? 'timeline' : 'diagram');

/**
 * The pane as the page shows it: a view switch clicked a moment ago shows at once, before the host has saved it (the store's
 * `views`, dropped once the host's state holds it). The same object while nothing was clicked.
 */
export function useShownSession(session: RunSession): RunSession {
  const choice = useStoreSelector((state) => state.views[session.id]);
  return useMemo(() => {
    if (!choice) return session;
    return { ...session, ...(choice.presentation !== undefined ? { graphViewMode: choice.presentation } : {}) };
  }, [session, choice]);
}

/** A view switch: drawn at once, saved by the host (the Mighty view's presentation), taken back if the call fails or the host did not take it. */
export function useViewSwitch(paneId: string): (choice: ViewChoice) => void {
  const { bridge, store } = useServices();
  return useCallback((choice: ViewChoice) => {
    store.dispatch({ kind: 'view', paneId, choice });
    const saved = bridge.call('mightySetPresentation', { paneId, mode: choice.presentation });
    // Answered: the next delta decides (a choice the host did not take goes back to its view); failed: back at once.
    saved.then(() => store.dispatch({ kind: 'view', paneId, choice, saved: true }), () => store.dispatch({ kind: 'view', paneId, choice, revert: true }));
  }, [bridge, store, paneId]);
}

/**
 * The pane's Mighty view in place of its conversation: the bar (diagram | timeline, the style title, the pane's
 * totals) over the chosen view. While it is on the page the host pushes its model (`mightyVisible`).
 */
export function MightyView({ session, fixed = false }: {
  session: RunSession;
  /** Only the view the pane shows is there (the web, on a computer that cannot send the other): no switch. */
  fixed?: boolean;
}) {
  const { bridge, store, t } = useServices();
  const { mightyPane, pendingList, own, steered, noticeAim } = useStoreSelector(
    (state) => ({
      mightyPane: state.mighty[session.id],
      pendingList: state.pending[session.id],
      own: state.ownSubmits[session.id] ?? 0,
      steered: state.steered?.paneId === session.id ? state.steered : undefined,
      noticeAim: state.aimed?.paneId === session.id ? state.aimed : undefined,
    }),
    shallowEqual,
  );
  const mighty = mightyPane ?? emptyMighty;
  const presentation = presentationOf(session);
  const choose = useViewSwitch(session.id);
  // The request the composer just sent, drawn in every view until the host's block replaces it (natural submit B1), and the
  // count of own sends every view moves on (B2).
  const pending = shownInMighty(pendingList);
  // What the diagram keeps while the timeline shows (macOS MightyGraphView openedCards, resultHeights): the cards the user opened
  // and the newest result's measured height, so it comes back as it was.
  const [opened, setOpened] = useState<ReadonlySet<string>>(() => new Set());
  const [measured, setMeasured] = useState<Record<string, number>>({});
  const memory = useMemo<DiagramMemory>(() => ({ opened, setOpened, measured, setMeasured }), [opened, measured]);
  // A block the diagram opens on next (a timeline row opened, a notice's 이동): selected, the camera on it.
  const [aim, setAim] = useState<Aim | null>(null);
  const aimed = useCallback(() => setAim(null), []);
  const aimAt = useCallback((nodeId: string, fallbackNodeId?: string) => setAim({ nodeId, fallbackNodeId }), []);
  const reveal = useCallback((nodeId: string, fallbackNodeId: string) => {
    aimAt(nodeId, fallbackNodeId);
    if (presentationOf(session) !== 'diagram') choose({ presentation: 'diagram' });
  }, [aimAt, choose, session]);
  // A send that went into the running run as a new turn (steered): the diagram opens on its steer block, else on the request.
  const steerSeen = useRef(steered?.seq ?? 0);
  useEffect(() => {
    if (!steered || steered.paneId !== session.id || steered.seq === steerSeen.current) return;
    steerSeen.current = steered.seq;
    const runs = session.graphRuns ?? [];
    const run = runs.find((r) => r.id === steered.runId) ?? newestRequestRun(runs);
    if (!run) return;
    const steer = [...run.agents].reverse().find((agent) => agent.kind === 'steer');
    aimAt(steer ? nodeId(run.id, 'agent:' + steer.id) : nodeId(run.id, RequestStep), nodeId(run.id, RequestStep));
  }, [steered, session.id, session.graphRuns, aimAt]);
  // MC-90: a notice's 이동: the diagram opens on its run's request block (the newest request when the run is gone or unknown).
  const aimSeen = useRef(noticeAim?.seq ?? 0);
  useEffect(() => {
    if (!noticeAim || noticeAim.paneId !== session.id || noticeAim.seq === aimSeen.current) return;
    aimSeen.current = noticeAim.seq;
    const runs = session.graphRuns ?? [];
    const run = (noticeAim.runId ? runs.find((r) => r.id === noticeAim.runId) : undefined) ?? newestRequestRun(runs);
    if (run) reveal(nodeId(run.id, RequestStep), nodeId(run.id, RequestStep));
    else if (presentationOf(session) !== 'diagram') choose({ presentation: 'diagram' });
  }, [noticeAim, session, reveal, choose]);
  // A pane kept mounted behind another tab is not on the page: the host pushes its model only while it shows.
  const shown = useContext(PaneShownContext);
  useEffect(() => {
    if (!shown) return;
    void bridge.call('mightyVisible', { paneId: session.id, visible: true });
    return () => void bridge.call('mightyVisible', { paneId: session.id, visible: false });
  }, [bridge, session.id, shown]);
  // MC-303: watch session ID removals once per Store (shared across MightyViews) and release resources if this pane closed.
  useEffect(() => {
    const paneId = session.id;
    const unwatch = watchStorePaneCleanup(store);
    return () => {
      unwatch();
      const sessions = store.getState().snapshot?.sessions;
      if (sessions && !sessions.some((s) => s.id === paneId)) {
        releasePaneResources(paneId);
      }
    };
  }, [store, session.id]);
  return (
    <div className="mighty" data-testid="mighty" data-presentation={presentation}>
      <div className="mighty-bar">
        {!fixed && <span className="mighty-switch" role="group" aria-label={t('graph.view.switch')}>
          {(['diagram', 'timeline'] as const).map((mode) => (
            <button key={mode} type="button" className={mode === presentation ? 'on' : ''} data-presentation={mode}
              title={t(mode === 'diagram' ? 'tooltip.mighty.modeDiagram' : 'tooltip.mighty.modeTimeline')}
              onClick={() => { if (mode !== presentation) choose({ presentation: mode }); }}>
              <Icon name={mode === 'diagram' ? 'share-2' : 'list'} size={12} weight={2} />{t('graph.view.' + mode)}
            </button>
          ))}
        </span>}
        <span className="mighty-header" title={t('tooltip.mighty.header')}>{mighty.inputs?.header ?? t('graph.view.mighty')}</span>
        <span className="mighty-summary" title={mighty.inputs?.summaryHelp} data-testid="mighty-summary">{mighty.inputs?.summary ?? ''}</span>
      </div>
      {presentation === 'diagram' ? <Diagram session={session} mighty={mighty} memory={memory} aim={aim} onAimed={aimed} pending={pending} own={own} />
        : <Timeline session={session} aimedRunId={noticeAim?.runId} groups={mighty.timeline} older={mighty.older} history={mighty.inputs?.history} onOpenRow={aimAt} pending={pending} own={own} />}
      {/* MC-323: the read-aloud stop bar, as the conversation has it. */}
      <ReadAloudBar paneId={session.id} floating />
    </div>
  );
}

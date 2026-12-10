// MC-119: the sidebar's third tab (루프, ⌘3 / Ctrl+3), shown only when loopsEnabled.
// Groups loops by state (나를 기다림, 도는 중, 끝남, 완료); each row shows title, iteration n/max, cost meter, and state chip. MC-249: the
// 완료 group (loops the person completed) has a 선택 mode that deletes the chosen ones together.
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { useVirtualList } from '../conversation/virtualList';
import { Icon } from '../icons/Icon';
import { StatusGlyph, useCall, useMenu, type MenuItem } from '../shell/parts';
import { closeLoopDetail, openLoopCreateIn, openLoopDetail } from './events';
import {
  groupLoops, isFinished, iterationProgress, loopGroupKeys, loopMatches, loopRowText, meterFraction, rowChip, sanitizeDisplayText,
  unreadAgentNotesCount,
  type LoopGroup,
} from './model';
import { filterRemoteGroups, remoteGroupNote, remoteLoopKey, remoteLoopVerbs, type RemoteLoopVerb } from './remote';
import type { LoopRecord, RemoteLoopGroup } from './types';
import { useNow } from './useNow';
import './loops.css';

const groupDotTone: Record<LoopGroup, string> = {
  waiting: 'wait',
  running: 'run',
  finished: 'done',
  completed: 'stop',
};

const ESTIMATED_LOOP_ROW_HEIGHT = 74;

/** Windowed rows container for a single loop group (virtualizes past 50 rows, preserves keyboard nav & scroll-to-selected). */
function LoopGroupRows({
  items,
  selectedLoopId,
  keyOf,
  onSelect,
  renderRow,
  virtualize,
}: {
  items: readonly LoopRecord[];
  selectedLoopId: string | null;
  keyOf: (loop: LoopRecord) => string;
  onSelect: (loop: LoopRecord) => void;
  renderRow: (loop: LoopRecord) => ReactNode;
  virtualize: boolean;
}) {
  const rootRef = useRef<HTMLDivElement>(null);
  const getKey = useCallback((loop: LoopRecord) => keyOf(loop), [keyOf]);
  const estimate = useCallback(() => ESTIMATED_LOOP_ROW_HEIGHT, []);
  const list = useVirtualList({
    items,
    getKey,
    estimateHeight: estimate,
    rootRef,
    enabled: virtualize,
  });

  useEffect(() => {
    if (!list.windowed || !selectedLoopId) return;
    const index = items.findIndex((loop) => keyOf(loop) === selectedLoopId);
    if (index >= 0) list.scrollToIndex(index, 'nearest');
  }, [list.windowed, list.scrollToIndex, selectedLoopId, items, keyOf]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (items.length === 0) return;
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp' && event.key !== 'Home' && event.key !== 'End') return;
    const active = (event.target as HTMLElement | null)?.closest<HTMLElement>('[data-loop-id]');
    const currentId = active?.dataset.loopId ?? selectedLoopId;
    const currentIndex = currentId ? items.findIndex((loop) => keyOf(loop) === currentId) : -1;
    let nextIndex = currentIndex;
    if (event.key === 'ArrowDown') nextIndex = currentIndex < 0 ? 0 : Math.min(items.length - 1, currentIndex + 1);
    else if (event.key === 'ArrowUp') nextIndex = currentIndex < 0 ? items.length - 1 : Math.max(0, currentIndex - 1);
    else if (event.key === 'Home') nextIndex = 0;
    else if (event.key === 'End') nextIndex = items.length - 1;
    if (nextIndex === currentIndex || nextIndex < 0) return;
    event.preventDefault();
    const target = items[nextIndex]!;
    if (list.windowed) list.scrollToIndex(nextIndex, 'nearest');
    onSelect(target);
    const targetKey = keyOf(target);
    const focusTarget = () => {
      const buttons = rootRef.current?.querySelectorAll<HTMLElement>('[data-loop-id]');
      if (!buttons) return;
      for (const btn of buttons) {
        if (btn.dataset.loopId === targetKey) { btn.focus(); break; }
      }
    };
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(focusTarget);
    else focusTarget();
  };

  if (!list.windowed) {
    return (
      <div className="sidebar-loop-group-rows" ref={rootRef} onKeyDown={onKeyDown}>
        {items.map((loop) => renderRow(loop))}
      </div>
    );
  }

  return (
    <div
      className="sidebar-loop-group-rows"
      ref={rootRef}
      data-windowed="1"
      data-total-count={items.length}
      style={{ paddingTop: list.topPad, paddingBottom: list.bottomPad }}
      onKeyDown={onKeyDown}
    >
      {list.visibleItems.map(({ item, key }) => (
        <div key={key} data-vkey={key} ref={list.observeRow}>
          {renderRow(item)}
        </div>
      ))}
    </div>
  );
}

export function LoopTab({ search, selectedLoopId, virtualize = true }: { search: string; selectedLoopId: string | null; virtualize?: boolean }) {
  const { t, store } = useServices();
  const call = useCall();
  const menu = useMenu();
  const loops = useStoreSelector((state) => state.loops.loops);
  // MC-135: a loop starts in a workspace (the active one first; the sheet lets the person pick another).
  const startWorkspaceId = useStoreSelector((state) => {
    const snap = state.snapshot;
    if (!snap) return null;
    const local = snap.workspaces.filter((w) => !w.remote);
    return (local.find((w) => w.id === snap.activeWorkspaceId) ?? local[0])?.id ?? null;
  });
  // One string, so a push that opens or closes no pane draws nothing here; convert once to a Set for O(1) lookup.
  const openPaneIdsRaw = useStoreSelector((state) => (state.snapshot?.sessions ?? []).map((s) => s.id).join('\n'));
  const openPanes = useMemo(() => new Set(openPaneIdsRaw ? openPaneIdsRaw.split('\n') : []), [openPaneIdsRaw]);
  const [folded, setFolded] = useState<string[]>([]);
  const toggleGroup = (key: string) => {
    setFolded((prev) => (prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key]));
  };

  // MC-249: the 완료 group's 선택 mode and the loops picked in it.
  const [picking, setPicking] = useState(false);
  const [picked, setPicked] = useState<string[]>([]);
  const stopPicking = () => { setPicking(false); setPicked([]); };
  const togglePicked = (id: string) => setPicked((prev) => (prev.includes(id) ? prev.filter((p) => p !== id) : [...prev, id]));
  const deleteLoops = (ids: string[]) => {
    if (ids.length === 0) return;
    if (selectedLoopId && ids.includes(selectedLoopId)) closeLoopDetail();
    call('loopDelete', { ids });
    stopPicking();
  };

  // MC-293: each connected computer's loops, in a group of that computer's own after this computer's.
  const remoteGroups = useStoreSelector((state) => state.remoteLoops);
  const remoteShown = useMemo(() => filterRemoteGroups(remoteGroups, (loop) => loopMatches(loop, search)), [remoteGroups, search]);

  const now = useNow(loops.some((loop) => loop.state === 'running'), 15_000);
  const shown = useMemo(() => loops.filter((loop) => loopMatches(loop, search)), [loops, search]);
  const groups = useMemo(() => groupLoops(shown), [shown]);

  const openPane = (paneId: string) => {
    closeLoopDetail();
    store.dispatch({ kind: 'choose', paneId });
    call('selectSession', { id: paneId });
  };

  const rowMenu = (loop: LoopRecord): MenuItem[] => {
    const items: MenuItem[] = [];
    if (loop.state === 'running') {
      items.push(loop.pausing
        ? { label: t('loop.ui.action.resume'), action: () => call('loopResume', { id: loop.id }) }
        : { label: t('loop.ui.action.pause'), action: () => call('loopPause', { id: loop.id }) });
      items.push({ label: t('loop.ui.action.stop'), action: () => call('loopStop', { id: loop.id }) });
    } else if (loop.state === 'paused') {
      items.push({ label: t('loop.ui.action.resume'), action: () => call('loopResume', { id: loop.id }) });
      items.push({ label: t('loop.ui.action.stop'), action: () => call('loopStop', { id: loop.id }) });
    }
    items.push({ label: t('loop.ui.action.viewInPane'), action: () => openPane(loop.paneId) });
    // MC-249: 병합 → 완료 → 삭제: a finished loop is completed first; only a completed one is deleted.
    if (isFinished(loop) && !loop.completedAt) {
      items.push({ separator: true }, { label: t('loop.ui.action.complete'), action: () => call('loopComplete', { id: loop.id }) });
    } else if (loop.completedAt) {
      items.push({ separator: true }, { label: t('loop.ui.action.forget'), action: () => deleteLoops([loop.id]) });
    }
    return items;
  };

  // MC-293: a connected computer's loop: its row's menu steers it there, while its computer is connected.
  const remoteVerbLabels: Record<RemoteLoopVerb, string> = {
    pause: 'loop.ui.action.pause', resume: 'loop.ui.action.resume', stop: 'loop.ui.action.stop',
    note: 'loop.ui.notes.title', merge: 'loop.ui.detail.merge', forget: 'loop.ui.action.complete',
  };
  const remoteRowMenu = (loop: LoopRecord, group: RemoteLoopGroup): MenuItem[] => {
    const items: MenuItem[] = remoteLoopVerbs(loop, group.live)
      .filter((verb) => verb !== 'note')
      .map((verb) => ({ label: t(remoteVerbLabels[verb]), action: () => call('remoteLoopAction', { connectionId: group.connectionId, id: loop.id, verb }) }));
    const paneHere = loop.remotePaneId;
    if (paneHere && openPanes.has(paneHere)) items.push({ label: t('loop.ui.action.viewInPane'), action: () => openPane(paneHere) });
    return items;
  };

  const renderRow = (loop: LoopRecord, pickable = false, remote?: RemoteLoopGroup) => {
    const key = remote ? remoteLoopKey(remote.connectionId, loop.id) : loop.id;
    const chip = rowChip(loop, remote ? false : openPanes.has(loop.paneId), t);
    const text = loopRowText(loop, t, now);
    const finished = isFinished(loop);
    // MC-132: the meter shows the iterations used (a loop has no cost limit for now); the cost stays as text.
    const progress = iterationProgress(loop);
    const share = meterFraction(progress.current, progress.max);
    const warn = share >= 0.8 && !finished;
    const selected = key === selectedLoopId;
    const safeTitle = sanitizeDisplayText(loop.title);
    const safeDetail = sanitizeDisplayText(text.detail);
    const unreadNotes = unreadAgentNotesCount(loop);
    const latestUnread = unreadNotes > 0 ? [...(loop.agentNotes ?? [])].reverse().find((n) => !n.delivered) : undefined;
    const unreadPreview = latestUnread ? `${sanitizeDisplayText(latestUnread.from)}: ${sanitizeDisplayText(latestUnread.text)}` : t('loop.ui.notes.pending');
    const isPicked = pickable && picked.includes(loop.id);
    return (
      <button
        key={key}
        type="button"
        className={'sidebar-loop-row' + (selected ? ' selected' : '') + (finished ? ' finished' : '') + (isPicked ? ' picked' : '')}
        data-testid="sidebar-loop-row"
        data-loop-id={key}
        aria-current={selected ? 'true' : undefined}
        aria-pressed={pickable ? isPicked : undefined}
        aria-label={pickable ? t('loop.ui.completed.pick', { title: safeTitle }) : undefined}
        title={`${safeTitle}\n${safeDetail}\n${text.cost}`}
        onClick={() => (pickable ? togglePicked(loop.id) : openLoopDetail(key))}
        onContextMenu={(event) => menu.atPointer(event, remote ? remoteRowMenu(loop, remote) : rowMenu(loop))}
      >
        <span className="sidebar-loop-row-head">
          {pickable
            ? <span className={'sidebar-loop-pick' + (isPicked ? ' on' : '')} data-testid="sidebar-loop-pick" aria-hidden="true">{isPicked && <Icon name="check" size={10} weight={3} />}</span>
            : loop.state === 'running' ? <StatusGlyph tone="run" size={13} /> : <span className={'loop-dot tone-' + chip.tone} aria-hidden="true" />}
          <span className="sidebar-loop-row-title">{safeTitle}</span>
          {unreadNotes > 0 && (
            <span className="loop-state-chip tone-run" data-testid="sidebar-loop-unread-notes" title={unreadPreview}>
              <Icon name="message-square-text" size={10} weight={2} /> {unreadNotes}
            </span>
          )}
          <span className={'loop-state-chip tone-' + chip.tone} data-testid="sidebar-loop-chip">{chip.label}</span>
        </span>
        <span className="sidebar-loop-row-sub">
          <span className="sidebar-loop-row-detail" data-testid="sidebar-loop-detail">{safeDetail}</span>
        </span>
        {(
          <span className="sidebar-loop-row-meter">
            <span className={'loop-meter' + (warn ? ' warn' : finished && loop.state === 'passed' ? ' done' : '')} aria-hidden="true">
              <span className="loop-meter-fill" style={{ width: `${Math.round(share * 100)}%` }} />
            </span>
            <span className="sidebar-loop-row-cost">{text.cost}</span>
          </span>
        )}
      </button>
    );
  };

  return (
    <div className="sidebar-loops" role="tabpanel" data-testid="sidebar-loops">
      <button
        type="button"
        className="sidebar-list-add"
        data-testid="sidebar-start-loop"
        disabled={!startWorkspaceId}
        title={startWorkspaceId ? t('loop.ui.startButton') : t('loop.ui.noWorkspaceToStart')}
        onClick={() => { if (startWorkspaceId) openLoopCreateIn(startWorkspaceId); }}
      >
        <Icon name="plus" size={13} />{t('loop.ui.startButton')}
      </button>
      {groups.map(({ group, loops: items }) => {
        const isFolded = folded.includes(group);
        const completed = group === 'completed';
        const pickable = completed && picking;
        const pickedHere = completed ? picked.filter((id) => items.some((loop) => loop.id === id)) : [];
        return (
          <div key={group} className="sidebar-loop-group" data-testid={'sidebar-loop-group-' + group}>
            <div className="sidebar-loop-group-head">
              <button
                type="button"
                className="sidebar-loop-group-header"
                aria-expanded={!isFolded}
                onClick={() => toggleGroup(group)}
              >
                <Icon name={isFolded ? 'chevron-right' : 'chevron-down'} size={10} weight={2.6} />
                <span className={'loop-dot tone-' + groupDotTone[group]} aria-hidden="true" />
                <span>{t(loopGroupKeys[group])}</span>
                <span className="sidebar-section-count">{items.length}</span>
              </button>
              {/* MC-249: 완료 → 삭제: pick completed loops and delete them together. */}
              {completed && !isFolded && !picking && (
                <button type="button" className="sidebar-loop-group-action" data-testid="sidebar-loops-select"
                  title={t('loop.ui.completed.selectHelp')} onClick={() => setPicking(true)}>
                  {t('loop.ui.completed.select')}
                </button>
              )}
            </div>
            {pickable && !isFolded && (
              <div className="sidebar-loop-pickbar" data-testid="sidebar-loops-pickbar">
                <button type="button" className="sidebar-loop-group-action" data-testid="sidebar-loops-select-all"
                  onClick={() => setPicked(items.map((loop) => loop.id))}>
                  {t('loop.ui.completed.selectAll')}
                </button>
                <button type="button" className="sidebar-loop-group-action danger" data-testid="sidebar-loops-delete"
                  disabled={pickedHere.length === 0} onClick={() => deleteLoops(pickedHere)}>
                  {t('loop.ui.completed.delete', { count: pickedHere.length })}
                </button>
                <button type="button" className="sidebar-loop-group-action" data-testid="sidebar-loops-select-cancel" onClick={stopPicking}>
                  {t('loop.ui.completed.cancel')}
                </button>
              </div>
            )}
            {!isFolded && (
              <LoopGroupRows
                items={items}
                selectedLoopId={selectedLoopId}
                keyOf={(loop) => loop.id}
                onSelect={(loop) => (pickable ? togglePicked(loop.id) : openLoopDetail(loop.id))}
                renderRow={(loop) => renderRow(loop, pickable)}
                virtualize={virtualize}
              />
            )}
          </div>
        );
      })}
      {remoteShown.map((group) => {
        const foldKey = 'remote:' + group.connectionId;
        const isFolded = folded.includes(foldKey);
        const note = remoteGroupNote(group);
        return (
          <div key={foldKey} className="sidebar-loop-group" data-testid="sidebar-remote-loops" data-connection-id={group.connectionId}>
            <div className="sidebar-loop-group-head">
              <button type="button" className="sidebar-loop-group-header" aria-expanded={!isFolded} onClick={() => toggleGroup(foldKey)}>
                <Icon name={isFolded ? 'chevron-right' : 'chevron-down'} size={10} weight={2.6} />
                <span className={'loop-dot tone-' + (group.live ? 'done' : 'stop')} aria-hidden="true" data-testid="sidebar-remote-loops-dot" />
                <span>{t('remote.mirror.server', { name: group.hostName })}</span>
                <span className="sidebar-section-count">{group.loops.length}</span>
              </button>
            </div>
            {!isFolded && note && (
              <div className="sidebar-remote-loop-note" role={note.key === 'error' ? 'alert' : undefined} data-testid="sidebar-remote-loops-note">
                {note.text ?? t(note.key)}
              </div>
            )}
            {!isFolded && (
              <LoopGroupRows
                items={group.loops}
                selectedLoopId={selectedLoopId}
                keyOf={(loop) => remoteLoopKey(group.connectionId, loop.id)}
                onSelect={(loop) => openLoopDetail(remoteLoopKey(group.connectionId, loop.id))}
                renderRow={(loop) => renderRow(loop, false, group)}
                virtualize={virtualize}
              />
            )}
          </div>
        );
      })}
      {shown.length === 0 && remoteShown.length === 0 && (
        <div className="sidebar-bots-empty" data-testid="sidebar-loops-empty">
          <span>{t(search.trim().length > 0 ? 'sidebar.noSearchResults' : 'loop.ui.empty')}</span>
        </div>
      )}
    </div>
  );
}

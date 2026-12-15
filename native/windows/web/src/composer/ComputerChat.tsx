import { useCallback, useEffect, useState } from 'react';
import { shallowEqual, useServices } from '../app/context';
import { providerLabel } from '../conversation/format';
import { applications, supportsComputerMode, validSubject, type ComputerTask } from '../jarvis/computerTask';
import { activeLoopForPane } from '../loops/model';
import { usePaneStoreSelector } from '../pane/shown';
import { useHostCapabilities } from '../slot/host';
import type { StoreState } from '../store/store';
import { useWebTest, validWebTestUrl } from './webTest';

type Task = { scenario: 'direct' } | { scenario: 'test'; subject?: string } | ComputerTask;

/** A handle can be assigned to any workspace chat. It identifies the pane, never an unattended sender's permission. */
function sourceOf(state: StoreState, paneId: string) {
  const session = state.snapshot?.sessions.find(s => s.id === paneId);
  if (!session || session.kind !== 'claude' || !['codex', 'claude'].includes(session.provider)
      || session.parentSessionId || session.ownerSessionId || session.compareMember || session.askTarget) return null;
  const workspace = state.snapshot?.workspaces.find(w => w.id === session.workspaceId);
  const pane = state.shell?.panes.find(p => p.id === paneId);
  if (!workspace || workspace.remote || workspace.ssh || pane?.mirror || pane?.ssh) return null;
  const composer = state.composers[paneId];
  const permissionMode = session.settings?.permissionMode;
  const blocked = () => {
    if (!composer?.pills || composer.starting || composer.checkingRuntime || composer.checkingModels || composer.hold
        || !permissionMode || composer.pills.provider !== session.provider
        || !!composer.pills.unlocked !== (permissionMode === 'fullAccess')) return 'composer.waitReady';
    if (!supportsComputerMode(session.provider, permissionMode)) return 'computerUse.chat.permission';
    if (session.bot?.asleep || state.shell?.bots?.some(b => b.id === paneId && b.asleep)) return 'bot.asleep.refused';
    if (session.bot?.fallbackOrigin) return 'computerUse.chat.fallback';
    // The ordinary CLI has a style row too. Only a selected guide takes over the editor.
    if (composer.guided || (session.mightyStyle && session.agentViewMode === 'mighty' && session.provider === 'claude')) {
      return 'computerUse.chat.guided';
    }
    if (composer.queue.remote) return 'computerUse.chat.unavailable';
    if (activeLoopForPane(state.loops.loops, paneId)) return 'computerUse.chat.loop';
    if (pane?.waiting || state.permissions[paneId]?.length || state.cards[paneId]?.some(c =>
      ['permission', 'questionnaire', 'plan', 'antigravity', 'terminalPrompt', 'login'].includes(c.kind))) return 'jarvis.assistant.waiting';
    if (session.status === 'running' || state.pending[paneId]?.some(p => p.phase === 'sending' || p.phase === 'started')
        || composer.busy || composer.stopping || composer.primary !== 'send'
        || composer.queue.items.length || composer.queue.held.length) return 'computerUse.chat.busy';
    if (composer.attachmentsLoading || composer.attachments.length) return 'computerUse.chat.textOnly';
    return composer.blocked ? 'jarvis.assistant.blocked' : null;
  };
  return {
    paneId, workspaceId: session.workspaceId, provider: session.provider, permissionMode,
    botHandle: session.bot?.handle || undefined, resumeId: session.resumeId || undefined, blocked: blocked(),
  };
}

export function useComputerChat(paneId: string, text: string) {
  const { bridge, store, t } = useServices();
  const platform = useHostCapabilities()?.platform;
  const mac = platform === 'macos';
  const [selection, choose] = useState<Task | null>(null);
  const source = usePaneStoreSelector(state => mac || platform === 'windows' ? sourceOf(state, paneId) : null, shallowEqual);
  const test = useWebTest(selection?.scenario === 'test' && !source?.blocked ? source : null, mac);
  useEffect(() => {
    choose(previous => previous?.scenario === 'test' ? { scenario: 'test' } : previous);
  }, [paneId, source?.workspaceId, source?.provider, source?.resumeId]);
  // A suggestion can fill an untouched field. Even a deliberate edit back to empty wins over the latest check.
  const task = selection?.scenario === 'test' ? { ...selection, subject: selection.subject ?? test.url } : selection;
  const valid = task?.scenario === 'test' ? validWebTestUrl(task.subject)
    : task?.scenario === 'direct' || (!!task && validSubject(task, mac));
  const block = !source ? 'computerUse.chat.unavailable' : source.blocked ?? (text.trimStart().startsWith('/') ? 'computerUse.chat.plainText' : null);
  const testIssue = task?.scenario === 'test' ? test.issue ?? (task.subject && !valid ? t('computerUse.chat.testInvalid') : null) : null;
  const reason = task && block ? t(block, {
    handle: source?.botHandle ?? '',
    provider: providerLabel(source?.provider ?? ''),
    mode: t(source?.provider === 'codex' ? 'permission.label.onRequest' : 'permission.label.claude.acceptEdits'),
  }) : testIssue;
  const ready = !block && valid && !!text.trim() && (task?.scenario !== 'test' || test.ready);
  const submit = useCallback(async (sent: string) => {
    // Recheck just before the call. Never let a stale selection fall back to an ordinary send or queue.
    if (!ready || !task || !source || sent !== text || !shallowEqual(sourceOf(store.getState(), paneId), source)) {
      throw new Error(t('jarvis.assistant.blocked'));
    }
    const { blocked: _, ...target } = source;
    const result = await bridge.call<{ paneId: string }>('computerUseSend', { ...target, ...task, text: sent });
    if (result?.paneId !== paneId) throw new Error(t('remote.error.startFailed'));
    choose(null);
  }, [bridge, paneId, ready, source, store, t, task, text]);
  return { available: !!source, task, choose, ready, submit, mac, reason, valid, test };
}

export function ComputerFields({ computer, disabled, focusEditor }: {
  computer: ReturnType<typeof useComputerChat>; disabled: boolean; focusEditor(): void;
}) {
  const { t } = useServices();
  const { task, choose, mac, reason, valid, test } = computer;
  if (!task) return null;
  const invalid = task.scenario !== 'direct' && !!task.subject && !valid;
  const hint = task.scenario === 'direct' ? t('computerUse.chat.confirm')
    : task.scenario === 'test' ? t(computer.ready ? 'computerUse.chat.testReady' : 'computerUse.chat.testRequest')
    : invalid && task.scenario === 'chat' ? t('computerUse.chat.roomName')
    : t('jarvis.computer.' + (invalid ? 'invalid.' : 'note.') + task.scenario);
  const target = task.scenario === 'direct' ? '' : task.scenario === 'test'
    ? t('computerUse.chat.testTarget') : t('jarvis.computer.target.' + task.scenario);
  return (
    <div className="computer-fields" data-testid="computer-fields">
      <div role="group" className="computer-options" aria-label={t('jarvis.computer.title')}>
        {(['direct', 'web', 'test', 'app', 'chat'] as const).map(scenario => (
          <button type="button" key={scenario} aria-pressed={task.scenario === scenario} disabled={disabled}
            data-testid={'computer-' + scenario} onClick={() => {
              if (task.scenario !== scenario) choose(scenario === 'direct' || scenario === 'test' ? { scenario } : { scenario, subject: '' });
              if (scenario === 'direct') focusEditor();
            }}>
            {t(scenario === 'direct' || scenario === 'test' ? 'computerUse.chat.' + scenario : 'jarvis.computer.' + scenario)}
          </button>
        ))}
      </div>
      {task.scenario === 'app' ? (
        <select className="computer-subject" data-testid="computer-subject" value={task.subject}
          autoFocus disabled={disabled} aria-label={target}
          onChange={e => choose({ ...task, subject: e.currentTarget.value })}>
          <option value="">{target}</option>
          {applications(mac).map(id => <option key={id} value={id}>{t('jarvis.computer.app.' + id)}</option>)}
        </select>
      ) : task.scenario !== 'direct' && (
        <input key={task.scenario} className="computer-subject" data-testid="computer-subject"
          type={task.scenario === 'web' || task.scenario === 'test' ? 'url' : 'text'} autoFocus autoComplete="off" spellCheck={false}
          value={task.subject}
          aria-invalid={invalid} aria-label={target} placeholder={target} disabled={disabled}
          onChange={e => choose({ ...task, subject: e.currentTarget.value })}
          onKeyDown={e => {
            if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229) {
              e.preventDefault();
              focusEditor();
            }
          }} />
      )}
      <div className="computer-note" data-warning={!!reason || invalid}>
        <span role="status"><strong>{t('computerUse.chat.here')}</strong> · {reason ?? hint}</span>
        {task.scenario === 'test' && test.checked && <>
          {test.settings && <button type="button" className="composer-text-button" data-testid="computer-test-settings"
            disabled={disabled} onClick={() => void test.check(true)}>
            {t('settings.settingsWindowTitle')} → {t('settings.components.sectionTitle')}
          </button>}
          <button type="button" className="composer-text-button" data-testid="computer-test-recheck"
            disabled={disabled} onClick={() => void test.check()}>{t('guidedPanel.recheckButton')}</button>
        </>}
      </div>
    </div>
  );
}

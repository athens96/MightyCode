// MC-364. A selected destination is a specific conversation and access level, not just the frontmost pane.
import type { Store, StoreState } from '../store/store';
import { providerLabel } from '../conversation/format';
import { activeLoopForPane } from '../loops/model';
import { extractSpeakableText, findFinalAssistantEntry } from '../composer/readAloud';
import type { RunSession } from '../store/models';

export interface Target {
  paneId: string;
  workspaceId: string;
  provider: string;
  resumeId?: string;
  permissionMode: string;
  networkAccess?: boolean;
  webSearch?: string;
  botHandle?: string;
}

export interface Destination {
  key: string;
  label: string;
  target: Target;
}

export function destinations(state: StoreState): Destination[] {
  const snapshot = state.snapshot;
  if (!snapshot) return [];
  const local = new Map(snapshot.workspaces.filter((w) => !w.remote && !w.ssh).map((w) => [w.id, w]));
  const excluded = new Set(state.shell?.panes.filter((p) => p.mirror || p.ssh).map((p) => p.id));
  const sleeping = new Set(state.shell?.bots?.filter((b) => b.asleep).map((b) => b.id));
  const result: Destination[] = [];
  for (const session of snapshot.sessions) {
    const { id: paneId, workspaceId, provider, bot } = session;
    const workspace = local.get(workspaceId);
    if (!workspace || !session.settings?.permissionMode || session.kind !== 'claude' || session.parentSessionId || session.ownerSessionId || excluded.has(paneId)) continue;
    if (bot && (snapshot.botsEnabled === false || sleeping.has(paneId))) continue;
    const target = {
      paneId, workspaceId, provider, permissionMode: session.settings.permissionMode, botHandle: bot?.handle,
      resumeId: session.resumeId || undefined,
      networkAccess: session.settings.networkAccess || undefined,
      webSearch: session.settings.webSearch === 'default' ? undefined : session.settings.webSearch,
    };
    const title = bot ? '@' + bot.handle : session.title;
    const label = [providerLabel(provider), workspace.name, title].join(' · ');
    result.push({ target, label, key: JSON.stringify(target) });
  }
  // Unnamed panes often share the same title and provider. Make the destination unambiguous.
  const labels = new Set<string>();
  const repeated = new Set<string>();
  for (const { label } of result) {
    if (labels.has(label)) repeated.add(label);
    labels.add(label);
  }
  for (const d of result) if (repeated.has(d.label)) d.label += ' · ' + d.target.paneId.slice(-6);
  return result;
}

export function sameDestinations(a: Destination[], b: Destination[]) {
  return a.length === b.length && a.every((d, i) => d.key === b[i]?.key && d.label === b[i]?.label);
}

export function blockReason(state: StoreState, session: RunSession) {
  const { id } = session;
  const composer = state.composers[id];
  const pane = state.shell?.panes.find((p) => p.id === id);
  if (state.permissions[id]?.length || pane?.waiting || pane?.attention || state.cards[id]?.some((c) =>
    ['permission', 'questionnaire', 'plan', 'antigravity', 'terminalPrompt', 'login'].includes(c.kind))) return 'waiting';
  if (session.status === 'running' || composer?.starting || composer?.stopping || state.pending[id]?.length) return 'working';
  if (session.draft || composer?.attachments.length || composer?.attachmentsLoading) return 'draft';
  if (!composer || composer.checkingModels || composer.checkingRuntime || composer.hold) return 'preparing';
  // The permission pill and the pane arrive independently. Never send with stale full-access wording.
  if (composer.pills && !!composer.pills.unlocked !== (session.settings.permissionMode === 'fullAccess')) return 'preparing';
  if (composer.busy || composer.blocked || composer.guided || composer.queue.items.length || composer.queue.held.length
      || !composer.pills || activeLoopForPane(state.loops.loops, id)) return 'blocked';
  return null;
}

/** The dashboard shows an excerpt of the last answer only, never tool results or progress messages. */
export function lastAnswer(session?: RunSession): string {
  if (!session || session.status !== 'completed') return '';
  const reply = findFinalAssistantEntry(session.logs);
  return reply && (!reply.phase || reply.phase === 'finalAnswer') ? extractSpeakableText(reply.text) : '';
}

interface Draft {
  text: string;
  sending: boolean;
  failed: boolean;
}

const empty: Draft = { text: '', sending: false, failed: false };

/** Store-scoped, in memory only. Switching modes mid-send can't retry, lose text, or restore an accepted draft. */
class Drafts {
  private byTarget = new Map<string, Draft>();
  private listeners = new Set<() => void>();
  last = '';
  read = (key: string) => this.byTarget.get(key) ?? empty;
  subscribe = (notify: () => void) => {
    this.listeners.add(notify);
    return () => { this.listeners.delete(notify); };
  };

  private set(key: string, draft: Draft) {
    this.last = key;
    if (draft.text) this.byTarget.set(key, draft);
    else this.byTarget.delete(key);
    for (const notify of this.listeners) notify();
  }

  edit(key: string, text: string) {
    if (key && !this.read(key).sending) this.set(key, { ...empty, text });
  }

  async send(key: string, submit: (text: string) => Promise<boolean>) {
    const { text, sending } = this.read(key);
    if (sending || !text.trim() || text.trimStart().startsWith('/')) return;
    this.set(key, { text, sending: true, failed: false });
    let accepted = false;
    try { accepted = await submit(text) === true; } catch { /* Keep the request for the user to review. */ }
    this.set(key, accepted ? empty : { text, sending: false, failed: true });
  }
}

const memories = new WeakMap<Store, Drafts>();

export function draftsFor(store: Store) {
  let drafts = memories.get(store);
  if (!drafts) memories.set(store, drafts = new Drafts());
  return drafts;
}

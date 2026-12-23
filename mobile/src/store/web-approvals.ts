import { create } from 'zustand';
import type { MobileWebApproval, MobileWebApprovals } from '@/api/types';
import { onHostRemoved } from '@/store/hosts';

/** MC-393: a new browser waiting to be allowed on one host. */
export interface WaitingBrowser extends Omit<MobileWebApproval, 'secondsLeft'> {
  computer: string;
  /** When the host stops waiting, on the phone's clock. */
  until: number;
}

const PICTURES = 6;

const text = (value: unknown): string => (typeof value === 'string' ? value : '');
const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

/**
 * The browser of `GET /m1/web-approvals`, or undefined when none waits. One without its six pictures is not shown: with
 * nothing to compare, the phone must not offer to allow it.
 */
export function parseWaiting(raw: MobileWebApprovals | undefined, receivedAt: number): WaitingBrowser | undefined {
  const item = list(raw?.approvals)[0] as Partial<MobileWebApproval> | null | undefined;
  if (!item || typeof item !== 'object') return undefined;
  const pictures = list(item.pictures).filter((p): p is string => typeof p === 'string' && p !== '');
  const { id, secondsLeft: left, access } = item;
  if (typeof id !== 'string' || id === '' || pictures.length !== PICTURES || list(item.pictures).length !== PICTURES) return undefined;
  if (typeof left !== 'number' || !Number.isFinite(left) || left <= 0) return undefined;
  return {
    id,
    computer: text(raw?.computer),
    name: text(item.name),
    pictures,
    until: receivedAt + left * 1000,
    access: {
      read: access?.read === true,
      execute: access?.execute === true,
      respond: access?.respond === true,
      settings: access?.settings === true,
    },
    workspaces: list(item.workspaces).flatMap((w) => {
      const { name, path } = (w ?? {}) as { name?: unknown; path?: unknown };
      return typeof name === 'string' ? [{ name, path: text(path) }] : [];
    }),
    bots: list(item.bots).filter((bot): bot is string => typeof bot === 'string'),
  };
}

interface WebApprovalsStore {
  waiting: Record<string, WaitingBrowser>;
  /** The asks whose sheet was closed without an answer: they stay on the alerts tab, and do not open again by themselves. */
  closed: Record<string, string>;
  /** The host whose own screen shows the card, so the sheet does not cover it. */
  screen: string | undefined;
  set: (hostId: string, browser: WaitingBrowser | undefined) => void;
  /** Forgets ask `id`; a newer one stays. */
  drop: (hostId: string, id: string) => void;
  close: (hostId: string, id: string) => void;
  show: (hostId: string | undefined) => void;
  clearHost: (hostId: string) => void;
}

function without<T>(record: Record<string, T>, key: string): Record<string, T> {
  if (!(key in record)) return record;
  const next = { ...record };
  delete next[key];
  return next;
}

export const useWebApprovalsStore = create<WebApprovalsStore>((set) => ({
  waiting: {},
  closed: {},
  screen: undefined,
  set: (hostId, browser) =>
    set((prev) => ({ waiting: browser ? { ...prev.waiting, [hostId]: browser } : without(prev.waiting, hostId) })),
  drop: (hostId, id) =>
    set((prev) => (prev.waiting[hostId]?.id === id ? { waiting: without(prev.waiting, hostId) } : prev)),
  close: (hostId, id) => set((prev) => ({ closed: { ...prev.closed, [hostId]: id } })),
  show: (hostId) => set({ screen: hostId }),
  clearHost: (hostId) =>
    set((prev) => ({ waiting: without(prev.waiting, hostId), closed: without(prev.closed, hostId) })),
}));

onHostRemoved((hostId) => useWebApprovalsStore.getState().clearHost(hostId));

const refreshers = new Map<string, () => void>();

export function registerWebApprovalsRefresh(hostId: string, refresh: () => void): () => void {
  refreshers.set(hostId, refresh);
  return () => {
    if (refreshers.get(hostId) === refresh) refreshers.delete(hostId);
  };
}

/** Reads the host again now; the answer of a read already on its way is dropped. */
export function refreshWebApprovals(hostId: string): void {
  refreshers.get(hostId)?.();
}

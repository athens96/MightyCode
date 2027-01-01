import { useSyncExternalStore } from 'react';

// A bridge call can outlive its card. Keep the lock until the call settles,
// including when Review closes and reopens over the original pane.
const pending = new Set<string>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

function notify() {
  for (const listener of listeners) listener();
}

export function useAnswering(key?: string) {
  const getSnapshot = () => !!key && pending.has(key);
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

export function startAnswer(key: string) {
  if (pending.has(key)) return false;
  pending.add(key);
  notify();
  return true;
}

export function finishAnswer(key: string) {
  pending.delete(key);
  notify();
}

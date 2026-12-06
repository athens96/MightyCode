import type { LoopListAnswer, LoopsState } from '../loops/types';
import { crossedLoopGap } from '../store/store';

export type LoopsPayload = {
  kind: 'loops';
  enabled: boolean;
  loops: LoopListAnswer['loops'];
  rev: LoopListAnswer['rev'];
};

const toPayload = (value: LoopListAnswer): LoopsPayload => ({
  kind: 'loops',
  enabled: Boolean(value.enabled),
  loops: Array.isArray(value.loops) ? value.loops : [],
  rev: value.rev,
});

export function startInitialLoopSync({
  callList,
  getLoops,
  dispatchLoops,
  onGapCrossed,
}: {
  callList: () => Promise<LoopListAnswer | null | undefined>;
  getLoops: () => LoopsState;
  dispatchLoops: (msg: LoopsPayload) => void;
  onGapCrossed: () => void;
}): () => void {
  let cancelled = false;
  void callList().then(
    (value) => {
      if (cancelled || !value) return;
      const sawGap = crossedLoopGap(getLoops());
      dispatchLoops(toPayload(value));
      if (sawGap) onGapCrossed();
    },
    () => {},
  );
  return () => {
    cancelled = true;
  };
}

export function startLoopResync({
  callList,
  dispatchLoops,
  onSettled,
  scheduleRetry,
  stillNeeded,
  retryMs = 1500,
}: {
  callList: () => Promise<LoopListAnswer | null | undefined>;
  dispatchLoops: (msg: LoopsPayload) => void;
  onSettled: () => void;
  scheduleRetry: () => void;
  /** Whether the page still needs the whole list after the answer was taken (it crossed a later push): asks again. */
  stillNeeded?: () => boolean;
  retryMs?: number;
}): () => void {
  let cancelled = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const retry = () => {
    if (!cancelled) timer = setTimeout(scheduleRetry, retryMs);
  };
  void callList().then(
    (value) => {
      if (cancelled) return;
      if (value) {
        dispatchLoops(toPayload(value));
        onSettled();
        if (stillNeeded?.()) retry();
      } else {
        retry();
      }
    },
    () => {
      retry();
    },
  );
  return () => {
    cancelled = true;
    if (timer !== undefined) clearTimeout(timer);
  };
}

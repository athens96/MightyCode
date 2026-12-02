import { router } from 'expo-router';
import { useEffect } from 'react';
import { AppState, Platform } from 'react-native';
import notifee from 'react-native-notify-kit';

import { liveProgressSettings } from '@/lib/push/live-progress-settings';
import { createLiveProgressSync } from '@/lib/push/live-sync';
import {
  cancelLiveProgress,
  clearAllLiveProgress,
  currentViewingSession,
  displayLiveProgress,
  handleNotificationEvent,
  openNotification,
  pushViewing,
  requestSync,
  setPushOpener,
  startPush,
  subscribeViewingSession,
} from '@/lib/push/runtime';
import { enabledKinds, pushSettings } from '@/lib/push/settings';
import { workspaceMute } from '@/lib/push/workspace-mute';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useLoopsStore } from '@/store/loops';

const LIVE_SYNC_DEBOUNCE_MS = 250;
const LIVE_SYNC_MAX_WAIT_MS = 1_000;

function openPath(path: string): void {
  try {
    router.push(path as never);
  } catch {
    // The navigator is not up yet; the notification stays in the shade to tap again.
  }
}

/**
 * Foreground push: start-up, taps, re-registering when the paired hosts or the notification
 * switches change, syncing Android live progress cards with connected hosts, and pausing the
 * viewing report in the background. Renders nothing.
 */
export function PushRoot() {
  // The pairings a push can come through: those holding a device token (the push key comes from it).
  const hostKey = useHostsStore((state) =>
    state.hosts
      .filter((host) => state.tokens[host.id])
      .map((host) => host.id)
      .join(','),
  );

  useEffect(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    void startPush().then((cleanup) => {
      if (gone) cleanup();
      else stop = cleanup;
    });
    setPushOpener(openPath);
    void notifee
      .getInitialNotification()
      .then((initial) => openNotification(initial?.notification))
      .catch(() => undefined);
    const stopForeground = notifee.onForegroundEvent((event) => void handleNotificationEvent(event));
    // Only the kinds go to the hosts: the crash-report switch alone sends nothing.
    let kinds = enabledKinds(pushSettings.get()).join(',');
    const stopSettings = pushSettings.subscribe(() => {
      const next = enabledKinds(pushSettings.get()).join(',');
      if (next === kinds) return;
      kinds = next;
      requestSync();
    });
    const appState = AppState.addEventListener('change', (state) => {
      if (state !== 'inactive') pushViewing.setActive(state === 'active');
    });

    // Sync Android Uber/KakaoMap live progress cards whenever live host/loop state moves.
    let liveSyncTimer: ReturnType<typeof setTimeout> | undefined;
    const cleanups: Array<() => void> = [];
    if (Platform.OS === 'android') {
      const coordinator = createLiveProgressSync({
        show: (spec) => displayLiveProgress(spec),
        cancel: (id, tag) => cancelLiveProgress(id, tag),
      });
      let reconcileSeq = 0;
      let settingsLoaded = false;
      let clearedWhileDisabled = false;
      const reconcileNow = async (): Promise<void> => {
        const seq = ++reconcileSeq;
        await liveProgressSettings.ready;
        settingsLoaded = true;
        if (gone || seq !== reconcileSeq) return;
        if (!liveProgressSettings.get().enabled) {
          if (!clearedWhileDisabled) {
            clearedWhileDisabled = true;
            clearAllLiveProgress();
          }
          if (coordinator.activeIds().length > 0) {
            await coordinator.clearAll();
          }
          return;
        }
        clearedWhileDisabled = false;
        const hosts = useHostsStore.getState().hosts;
        if (hosts.length > 0) {
          await Promise.all(hosts.map((host) => workspaceMute.load(host.id).catch(() => undefined)));
          if (gone || seq !== reconcileSeq) return;
        }
        if (!liveProgressSettings.get().enabled) {
          if (!clearedWhileDisabled) {
            clearedWhileDisabled = true;
            clearAllLiveProgress();
          }
          if (coordinator.activeIds().length > 0) {
            await coordinator.clearAll();
          }
          return;
        }
        const live = useLiveStore.getState();
        await coordinator.reconcile({
          hosts: useHostsStore.getState().hosts,
          states: live.states,
          details: live.details,
          loopsByHost: useLoopsStore.getState().hosts,
          viewing: currentViewingSession(),
          enabled: true,
          isWorkspaceMuted: (storageId, workspaceId) =>
            workspaceMute.mutedNow(storageId).includes(workspaceId),
        });
      };
      let liveSyncWaitStart: number | null = null;
      const scheduleReconcile = (): void => {
        if (settingsLoaded && !liveProgressSettings.get().enabled && clearedWhileDisabled && coordinator.activeIds().length === 0) {
          return;
        }
        const now = Date.now();
        if (liveSyncWaitStart === null) liveSyncWaitStart = now;
        const remainingMaxWait = Math.max(0, LIVE_SYNC_MAX_WAIT_MS - (now - liveSyncWaitStart));
        const delayMs = Math.min(LIVE_SYNC_DEBOUNCE_MS, remainingMaxWait);
        if (liveSyncTimer !== undefined) clearTimeout(liveSyncTimer);
        liveSyncTimer = setTimeout(() => {
          liveSyncTimer = undefined;
          liveSyncWaitStart = null;
          void reconcileNow().catch(() => undefined);
        }, delayMs);
      };
      cleanups.push(
        useLiveStore.subscribe(scheduleReconcile),
        useLoopsStore.subscribe(scheduleReconcile),
        useHostsStore.subscribe(scheduleReconcile),
        workspaceMute.subscribe(scheduleReconcile),
        subscribeViewingSession(scheduleReconcile),
        liveProgressSettings.subscribe(() => {
          if (liveProgressSettings.get().enabled) {
            clearedWhileDisabled = false;
          } else if (!clearedWhileDisabled) {
            clearedWhileDisabled = true;
            clearAllLiveProgress();
          }
          scheduleReconcile();
        }),
      );
      void liveProgressSettings.ready.then(() => {
        settingsLoaded = true;
        if (!gone) scheduleReconcile();
      });
    }

    return () => {
      gone = true;
      stop?.();
      setPushOpener(null);
      stopForeground();
      stopSettings();
      appState.remove();
      if (liveSyncTimer !== undefined) clearTimeout(liveSyncTimer);
      for (const cleanup of cleanups) cleanup();
    };
  }, []);

  useEffect(() => {
    if (hostKey !== '') requestSync();
  }, [hostKey]);

  return null;
}

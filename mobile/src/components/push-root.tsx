import { router } from 'expo-router';
import { useEffect } from 'react';
import { AppState, Platform } from 'react-native';
import notifee from 'react-native-notify-kit';

import { liveProgressSettings } from '@/lib/push/live-progress-settings';
import { createLiveProgressSync, LIVE_SYNC_REFRESH_MS } from '@/lib/push/live-sync';
import {
  cancelLiveProgress,
  clearAllLiveProgress,
  isAskingCard,
  clearAnsweredNotifications,
  currentViewingSession,
  displayLiveProgress,
  handleNotificationEvent,
  liveCardSettledAt,
  openNotification,
  pushViewing,
  registerKinds,
  releaseSettledLiveCard,
  requestSync,
  setLiveSyncHosts,
  setPushOpener,
  startPush,
  subscribeViewingSession,
} from '@/lib/push/runtime';
import { pushSettings } from '@/lib/push/settings';
import { workspaceMute } from '@/lib/push/workspace-mute';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useLoopsStore } from '@/store/loops';

const LIVE_SYNC_DEBOUNCE_MS = 250;
const LIVE_SYNC_MAX_WAIT_MS = 1_000;
/** A computer's moved state is held against the request notifications still up at most this often. */
const ANSWERED_CHECK_MS = 3_000;
/** A host whose live state moved this recently is drawn by the live sync; an older (stale or lost) one by its pushes. */
const LIVE_SYNC_FRESH_MS = 60_000;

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
    // Only the kinds go to the hosts: the crash-report switch alone sends nothing. The live card's switch adds or removes
    // `progress`, so a host stops sending live updates the moment it is off.
    let kinds = registerKinds().join(',');
    const kindsMoved = (): void => {
      const next = registerKinds().join(',');
      if (next === kinds) return;
      kinds = next;
      requestSync();
    };
    const stopSettings = pushSettings.subscribe(kindsMoved);
    const stopLiveKinds = liveProgressSettings.subscribe(kindsMoved);
    void liveProgressSettings.ready.then(kindsMoved);
    const appState = AppState.addEventListener('change', (state) => {
      if (state !== 'inactive') pushViewing.setActive(state === 'active');
      // An iPhone asks for live updates only while Live Activities are allowed, which the user may change in Settings.
      if (state === 'active' && Platform.OS === 'ios') kindsMoved();
      // In the background the pushes draw the cards again.
      if (state !== 'active') setLiveSyncHosts([]);
    });

    // MC-566, MC-582: a computer's newest state may say a request or a bot's question was answered whose push never reached this phone.
    let checkedStates = useLiveStore.getState().states;
    const movedHosts = new Set<string>();
    let answeredTimer: ReturnType<typeof setTimeout> | undefined;
    let checking = false;
    const checkAnswered = async (): Promise<void> => {
      answeredTimer = undefined;
      if (checking || AppState.currentState !== 'active') return;
      checking = true;
      const ids = [...movedHosts];
      movedHosts.clear();
      for (const id of ids) {
        const state = useLiveStore.getState().states[id];
        if (state !== undefined) await clearAnsweredNotifications(id, state).catch(() => undefined);
      }
      checking = false;
      if (movedHosts.size > 0) scheduleAnswered();
    };
    const scheduleAnswered = (): void => {
      if (gone || answeredTimer !== undefined) return;
      answeredTimer = setTimeout(() => void checkAnswered(), ANSWERED_CHECK_MS);
    };
    const stopAnswered = useLiveStore.subscribe(({ states }) => {
      if (states === checkedStates) return;
      for (const id of Object.keys(states)) if (states[id] !== checkedStates[id]) movedHosts.add(id);
      checkedStates = states;
      if (movedHosts.size > 0) scheduleAnswered();
    });

    // Sync Android Uber/KakaoMap live progress cards (an iPhone's Live Activities, MC-286) whenever live host/loop state moves.
    let liveSyncTimer: ReturnType<typeof setTimeout> | undefined;
    const cleanups: Array<() => void> = [];
    if (Platform.OS === 'android' || Platform.OS === 'ios') {
      const coordinator = createLiveProgressSync({
        show: (spec) => displayLiveProgress(spec),
        cancel: (id, tag) => cancelLiveProgress(id, tag),
        settledAt: (id) => liveCardSettledAt(id),
        release: (id) => releaseSettledLiveCard(id),
      });
      let reconcileSeq = 0;
      let settingsLoaded = false;
      const stateSeenAt = new Map<string, number>();
      let lastStates = useLiveStore.getState().states;
      const noteStates = (): void => {
        const states = useLiveStore.getState().states;
        if (states === lastStates) return;
        const now = Date.now();
        for (const id of Object.keys(states)) if (states[id] !== lastStates[id]) stateSeenAt.set(id, now);
        lastStates = states;
      };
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
            await coordinator.clearAll(isAskingCard);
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
            await coordinator.clearAll(isAskingCard);
          }
          return;
        }
        const live = useLiveStore.getState();
        // While the app is up, cards of hosts this phone is connected to come from their live state, not from pushes.
        const now = Date.now();
        setLiveSyncHosts(
          AppState.currentState === 'active'
            ? Object.keys(live.states).filter((id) => now - (stateSeenAt.get(id) ?? 0) < LIVE_SYNC_FRESH_MS)
            : [],
        );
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
        useLiveStore.subscribe(() => {
          noteStates();
          scheduleReconcile();
        }),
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
      // A quiet run moves no store: look again now and then so its card is shown again before its timeout ends it.
      const refresh = setInterval(scheduleReconcile, LIVE_SYNC_REFRESH_MS);
      cleanups.push(() => clearInterval(refresh));
    }

    return () => {
      gone = true;
      stop?.();
      setPushOpener(null);
      stopForeground();
      stopAnswered();
      if (answeredTimer !== undefined) clearTimeout(answeredTimer);
      stopSettings();
      stopLiveKinds();
      setLiveSyncHosts([]);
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

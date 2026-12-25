import { RefreshControl, ScrollView, StyleSheet, View } from 'react-native';
import { Stack, router, useLocalSearchParams } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { describeRepairNeeded } from '@/api/relay/transport';
import { AppUpdateBanner } from '@/components/app-update-banner';
import { HostWorkspaces } from '@/components/host-workspaces';
import { LoopsPoller } from '@/components/loops-poller';
import { ScreenShareEntry } from '@/components/screen-share-entry';
import { StoredNote } from '@/components/stored-note';
import { Button, EmptyState, ErrorBanner } from '@/components/ui';
import { useCapabilities } from '@/hooks/use-capabilities';
import { useHostPoll } from '@/hooks/use-host-poll';
import { useShownState } from '@/hooks/use-stored';
import { parseAppUpdate } from '@/lib/app-update';
import { hasCapability } from '@/lib/capabilities';
import { t } from '@/lib/i18n';
import { activeLoopCount } from '@/lib/loops';
import { useHostsStore } from '@/store/hosts';
import { useHostClient } from '@/store/live';
import { useLoopsStore } from '@/store/loops';
import { spacing, useStyles, usePalette, type Palette } from '@/theme';

/**
 * One host's workspaces and panes — the screen a pairing lands on and the host list
 * opens. The tabs show the same cards; this stack screen keeps the `/host/{id}` link.
 */

export default function HostScreen() {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const { hostId } = useLocalSearchParams<{ hostId: string }>();
  const host = useHostsStore((state) => state.hosts.find((entry) => entry.id === hostId));
  const client = useHostClient(hostId);
  const { state, storedAt } = useShownState(hostId);
  const poll = useHostPoll(hostId, client);
  const insets = useSafeAreaInsets();
  const capabilities = useCapabilities(hostId, client);
  const loopsData = useLoopsStore((store) => (hostId ? store.hosts[hostId]?.data : undefined));
  const activeLoops = activeLoopCount(loopsData);

  const needsRepair = useHostsStore(
    (store) => store.status[hostId ?? '']?.reachability === 'unauthorized',
  );

  if (!host) {
    return (
      <View style={styles.screen}>
        <EmptyState
          title={t('phone.workspaces.hostNotFound.title')}
          description={t('phone.workspaces.hostNotFound.description')}
        />
      </View>
    );
  }

  return (
    <View style={styles.screen}>
      <Stack.Screen options={{ title: state?.hostName ?? host.name }} />
      <LoopsPoller hostId={host.id} />

      {poll.needsRepair || needsRepair ? (
        <ErrorBanner message={describeRepairNeeded(poll.error)} />
      ) : poll.error ? (
        <ErrorBanner message={poll.error} />
      ) : null}

      {hasCapability(capabilities, 'appUpdate') ? (
        <AppUpdateBanner
          hostId={host.id}
          hostName={state?.hostName ?? host.name}
          update={parseAppUpdate(state?.appUpdate)}
        />
      ) : null}

      {storedAt !== undefined ? (
        <View style={styles.note}>
          <StoredNote at={storedAt} />
        </View>
      ) : null}

      <View style={styles.actions}>
        <ScreenShareEntry hostId={host.id} hostName={state?.hostName ?? host.name} />
        {hasCapability(capabilities, 'loops') ? (
          <Button
            compact
            label={activeLoops > 0 ? t('phone.loops.view.loopsCount', { count: activeLoops }) : t('loop.ui.tab')}
            onPress={() => router.push('/loops')}
          />
        ) : null}
        {hasCapability(capabilities, 'diskCleanup') ? (
          <Button
            compact
            label={t('diskCleanup.phone.open')}
            onPress={() => router.push(`/host/${encodeURIComponent(host.id)}/disk-cleanup`)}
          />
        ) : null}
      </View>

      <ScrollView
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + spacing.xl }]}
        refreshControl={
          <RefreshControl
            refreshing={poll.loading}
            onRefresh={poll.refresh}
            tintColor={palette.accent}
          />
        }
      >
        <HostWorkspaces
          hostId={host.id}
          state={state}
          stored={storedAt !== undefined}
          loading={poll.loading}
          onCreated={poll.refresh}
        />
      </ScrollView>
    </View>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    screen: { backgroundColor: palette.background, flex: 1 },
    content: { paddingHorizontal: spacing.lg, paddingTop: spacing.sm },
    note: { paddingHorizontal: spacing.lg, paddingTop: spacing.sm },
    actions: {
      alignItems: 'center',
      flexDirection: 'row',
      flexWrap: 'wrap',
      gap: spacing.md,
      paddingHorizontal: spacing.lg,
      paddingTop: spacing.sm,
    },
  });

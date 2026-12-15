import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { FlatList, StyleSheet, Text, View } from 'react-native';
import { router, Stack, useFocusEffect, useLocalSearchParams } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { BotsPoller } from '@/components/bots-poller';
import { GlanceHeader, GlanceUsageDetail, TaskRow } from '@/components/glance';
import { LoopsPoller } from '@/components/loops-poller';
import { Button, EmptyState, ErrorBanner, SegmentedControl } from '@/components/ui';
import { useGlance } from '@/hooks/use-glance';
import { useHostPoll } from '@/hooks/use-host-poll';
import { useNow } from '@/hooks/use-now';
import type { GlanceTask } from '@/lib/glance/model';
import { findWidgetTask, taskPath } from '@/lib/glance/target';
import { t } from '@/lib/i18n';
import { refreshBots } from '@/store/bots';
import { useDashboardStore } from '@/store/dashboard';
import { useHostsStore } from '@/store/hosts';
import { useHostClient } from '@/store/live';
import { refreshLoops } from '@/store/loops';
import { layout, spacing, useStyles, type Palette } from '@/theme';

/** On cold launch there may be no tabs underneath this screen. Reuse their bot and loop observers when they exist. */
function Reader({ id, request, onLoading }: {
  id: string; request: number; onLoading: (id: string, loading: boolean) => void;
}) {
  const hasTabs = useDashboardStore((store) => !!store.polls[id]);
  const client = useHostClient(id);
  const { loading, refresh } = useHostPoll(id, client);
  useEffect(() => onLoading(id, loading), [id, onLoading, loading]);
  useEffect(() => {
    if (!request) return;
    refresh();
    refreshBots(id);
    refreshLoops(id);
  }, [id, refresh, request]);
  return hasTabs ? null : <><BotsPoller hostId={id} /><LoopsPoller hostId={id} /></>;
}

/** A deep link contains only a keyed digest. Look it up in visible activities, then verify the target on the host. */
export default function GlanceScreen() {
  const styles = useStyles(makeStyles);
  const insets = useSafeAreaInsets();
  const { view, task } = useLocalSearchParams<{ view?: string; task?: string }>();
  const loaded = useHostsStore((s) => s.loaded);
  const salt = useHostsStore((s) => s.clientId);
  const [request, setRequest] = useState(0);
  const [loading, setLoading] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [focused, setFocused] = useState(false);
  const pending = useRef(0);
  const now = useNow(15_000, focused);
  const summary = useGlance(now);
  const { hosts, tasks, connected } = summary;
  const usage = view === 'usage' && !task;
  const refreshing = hosts.some(({ id }) => loading[id]);
  const onLoading = useCallback((id: string, active: boolean) => {
    setLoading((prev) => prev[id] === active ? prev : { ...prev, [id]: active });
  }, []);

  useFocusEffect(useCallback(() => {
    setFocused(true);
    setBusy(false);
    return () => {
      setFocused(false);
      pending.current++;
    };
  }, []));

  const open = useCallback((item: GlanceTask) => {
    const ticket = ++pending.current;
    setBusy(true);
    setMissing(false);
    void taskPath(item).catch(() => undefined).then((path) => {
      if (ticket !== pending.current) return;
      setBusy(false);
      if (path) router.push(path);
      else {
        setMissing(true);
        setRequest((count) => count + 1);
      }
    });
  }, []);

  const requestedAt = useMemo(() => task ? Date.now() : 0, [task]);
  const settled = hosts.every((h) => h.revoked || (h.tasksReady && h.checkedAt >= requestedAt));
  const target = task && typeof task === 'string' ? findWidgetTask(task, salt, tasks) : undefined;
  useEffect(() => {
    if (!focused || !task || !loaded || busy) return;
    // A cold start may still be waiting for the host's first state or the corresponding bot or loop revision.
    const missingTarget = () => {
      router.setParams({ task: undefined, view: 'tasks' });
      setMissing(true);
    };
    if (typeof task !== 'string' || !/^[a-zA-Z0-9_-]{43}$/.test(task) || !hosts.length) {
      missingTarget();
      return;
    }
    if (target) {
      router.setParams({ task: undefined, view: 'tasks' });
      open(target);
      return;
    }
    if (settled) {
      missingTarget();
      return;
    }
    const timer = setTimeout(missingTarget, 12_000);
    return () => clearTimeout(timer);
  }, [task, loaded, hosts.length, focused, target, open, busy, settled]);

  const select = (item: GlanceTask) => {
    if (task) router.setParams({ task: undefined, view: 'tasks' });
    open(item);
  };
  const refresh = () => {
    setMissing(false);
    setRequest((value) => value + 1);
  };
  return (
    <>
      {!router.canGoBack() && (
        <Stack.Screen options={{
          headerLeft: () => <Button label={t('phone.tabs.dashboard')} compact tone="ghost" onPress={() => router.replace('/')} />,
        }} />
      )}
      {hosts.map((h) => <Reader key={h.id + h.pairedAt} id={h.id} request={request} onLoading={onLoading} />)}
      <FlatList
        data={usage ? [] : tasks}
        keyExtractor={(row) => JSON.stringify([row.hostId, row.kind, row.id])}
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + spacing.xxl }]}
        onRefresh={refresh}
        refreshing={refreshing}
        renderItem={({ item }) => <TaskRow task={item} onSelect={select} />}
        ListHeaderComponent={
          <View style={styles.header}>
            {missing && <ErrorBanner message={t('glanceMobile.missing')} />}
            {busy || task ? <Text accessibilityLiveRegion="polite" style={styles.note}>{t('glanceMobile.verifying')}</Text> : null}
            {!hosts.length ? loaded && (
              <EmptyState
                title={t('glanceMobile.noHosts')}
                description={t('glanceMobile.widgetHint')}
                action={{ label: t('phone.hosts.addHost'), onPress: () => router.push('/connect') }}
              />
            ) : (
              <>
                <GlanceHeader summary={summary} />
                <SegmentedControl
                  value={usage ? 'usage' : 'tasks'}
                  options={[
                    { id: 'tasks', label: t('glanceMobile.tasks') },
                    { id: 'usage', label: t('glanceMobile.usage') },
                  ]}
                  onChange={(next) => {
                    pending.current++;
                    setBusy(false);
                    setMissing(false);
                    router.setParams({ task: undefined, view: next });
                  }}
                />
                {usage ? <GlanceUsageDetail summary={summary} now={now} /> : !tasks.length && !refreshing && (
                  <EmptyState
                    title={t(connected ? 'glanceMobile.noTasks' : 'glanceMobile.unknown')}
                    description={t(connected ? 'glanceMobile.noTasksHint' : 'glanceMobile.offline')}
                  />
                )}
              </>
            )}
          </View>
        }
      />
    </>
  );
}

const makeStyles = (palette: Palette) => StyleSheet.create({
  content: { paddingTop: spacing.lg, paddingHorizontal: layout.gutter },
  header: { gap: spacing.xl },
  note: { color: palette.textMuted, fontSize: 14 },
});

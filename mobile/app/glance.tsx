import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Pressable, RefreshControl, ScrollView, StyleSheet, Text, View } from 'react-native';
import { router, Stack, useFocusEffect, useLocalSearchParams } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { BotsPoller } from '@/components/bots-poller';
import {
  HostStrip, LimitsHelpSheet, LimitsSection, RunningList, SectionTitle, TaskSheet, UsageFooter, WaitingCard,
} from '@/components/glance';
import { LoopsPoller } from '@/components/loops-poller';
import { ActionListSheet } from '@/components/sheets';
import { Button, EmptyState, ErrorBanner } from '@/components/ui';
import { useGlance } from '@/hooks/use-glance';
import { useHostPoll } from '@/hooks/use-host-poll';
import { useNow } from '@/hooks/use-now';
import type { GlanceHost, GlanceTask } from '@/lib/glance/model';
import { findWidgetTask, taskPath } from '@/lib/glance/target';
import { language, t } from '@/lib/i18n';
import { refreshBots } from '@/store/bots';
import { useDashboardStore } from '@/store/dashboard';
import { useHostsStore } from '@/store/hosts';
import { useHostClient } from '@/store/live';
import { refreshLoops } from '@/store/loops';
import { layout, spacing, usePalette, useStyles, type Palette } from '@/theme';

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

const hostPath = (id: string) => `/host/${encodeURIComponent(id)}` as const;

/**
 * MC-475: "지금", the screen every part of the home widget opens. No tabs: the computers, what needs an answer, the
 * remaining limits, what is running, then today's usage folded. A widget link says where to land (`view=limits`,
 * `view=limits-help`, `view=new`) or which task to show (`task=<keyed digest>`, `answer=1` to type a reply). A task opens in
 * a sheet; the chat opens from there only after the computer confirms the task is still there and visible.
 */
export default function GlanceScreen() {
  const styles = useStyles(makeStyles);
  const palette = usePalette();
  const insets = useSafeAreaInsets();
  const { view, task, answer } = useLocalSearchParams<{ view?: string; task?: string; answer?: string }>();
  const loaded = useHostsStore((s) => s.loaded);
  const salt = useHostsStore((s) => s.clientId);
  const [request, setRequest] = useState(0);
  const [loading, setLoading] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [focused, setFocused] = useState(false);
  const [sheet, setSheet] = useState<{ task: GlanceTask; reply: boolean }>();
  const [help, setHelp] = useState(false);
  const [picker, setPicker] = useState(false);
  const scroll = useRef<ScrollView>(null);
  const [limitsAt, setLimitsAt] = useState<number>();
  // MC-492: `view=spend` (a bot screen's 사용 내역 보기) opens today's usage and goes to it.
  const [usageAt, setUsageAt] = useState<number>();
  const [usageOpen, setUsageOpen] = useState(false);
  const pending = useRef(0);
  const now = useNow(15_000, focused);
  const summary = useGlance(now);
  const { hosts, tasks, updatedAt } = summary;
  const refreshing = hosts.some(({ id }) => loading[id]);
  const waiting = tasks.filter((item) => item.waiting);
  const running = tasks.filter((item) => !item.waiting);
  const online = hosts.filter((host) => host.state);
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

  const refresh = useCallback(() => {
    setMissing(false);
    setRequest((value) => value + 1);
  }, []);

  /** The chat (or bot, or loop), once the computer confirms the task is still there and visible. */
  const open = useCallback((item: GlanceTask) => {
    const ticket = ++pending.current;
    setSheet(undefined);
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

  // A widget task link: wait for the computers' first state, then show the task's sheet (or say it is gone).
  const requestedAt = useMemo(() => task ? Date.now() : 0, [task]);
  const settled = hosts.every((h) => h.revoked || (h.tasksReady && h.checkedAt >= requestedAt));
  const target = task && typeof task === 'string' ? findWidgetTask(task, salt, tasks) : undefined;
  useEffect(() => {
    if (!focused || !task || !loaded) return;
    const gone = () => {
      router.setParams({ task: undefined, answer: undefined });
      setMissing(true);
    };
    if (typeof task !== 'string' || !/^[a-zA-Z0-9_-]{43}$/.test(task) || !hosts.length) {
      gone();
      return;
    }
    if (target) {
      router.setParams({ task: undefined, answer: undefined });
      setSheet({ task: target, reply: answer === '1' });
      return;
    }
    if (settled) {
      gone();
      return;
    }
    const timer = setTimeout(gone, 12_000);
    return () => clearTimeout(timer);
  }, [task, answer, loaded, hosts.length, focused, target, settled]);

  // The other widget areas: the limits, how to turn them on, and a new request.
  useEffect(() => {
    if (!focused || !loaded || !view) return;
    if (view === 'limits-help') {
      setHelp(true);
      router.setParams({ view: undefined });
    } else if (view === 'new') {
      if (!online.length && !settled) return;
      router.setParams({ view: undefined });
      if (online.length === 1) router.push(hostPath(online[0]!.id));
      else if (online.length > 1) setPicker(true);
    } else if ((view === 'limits' || view === 'usage') && limitsAt !== undefined) {
      scroll.current?.scrollTo({ y: limitsAt, animated: true });
      router.setParams({ view: undefined });
    } else if (view === 'spend') {
      setUsageOpen(true);
      if (usageAt === undefined) return;
      scroll.current?.scrollTo({ y: usageAt, animated: true });
      router.setParams({ view: undefined });
    }
  }, [view, focused, loaded, online, settled, limitsAt, usageAt]);

  const stamp = updatedAt > 0
    ? new Date(updatedAt).toLocaleTimeString(language(), { hour: '2-digit', minute: '2-digit' }) : '';
  const header = (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={t('glanceMobile.refresh')}
      onPress={refresh}
      disabled={refreshing}
      style={({ pressed }) => [styles.refresh, pressed && styles.pressed]}
    >
      <Text style={styles.refreshText}>↻ {refreshing ? t('glanceMobile.refreshing') : stamp ? t('glanceMobile.updatedAt', { time: stamp }) : t('glanceMobile.refresh')}</Text>
    </Pressable>
  );
  const openHost = (host: GlanceHost) => !host.revoked && router.push(hostPath(host.id));
  return (
    <>
      <Stack.Screen options={{
        title: t('glanceMobile.nowTitle'),
        headerRight: hosts.length ? () => header : undefined,
        ...(!router.canGoBack() ? {
          headerLeft: () => <Button label={t('phone.tabs.dashboard')} compact tone="ghost" onPress={() => router.replace('/')} />,
        } : {}),
      }} />
      {hosts.map((h) => <Reader key={h.id + h.pairedAt} id={h.id} request={request} onLoading={onLoading} />)}
      <ScrollView
        ref={scroll}
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + spacing.xxl }]}
        refreshControl={<RefreshControl refreshing={refreshing} onRefresh={refresh} />}
      >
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
            <HostStrip summary={summary} onOpen={openHost} />
            {waiting.length ? (
              <>
                <SectionTitle title={t('glanceMobile.needsYou', { count: waiting.length })} />
                {waiting.map((item) => (
                  <WaitingCard
                    key={JSON.stringify([item.hostId, item.kind, item.id])}
                    task={item}
                    hosts={hosts}
                    onAnswer={(chosen) => setSheet({ task: chosen, reply: true })}
                    onOpen={open}
                  />
                ))}
              </>
            ) : null}
            <View onLayout={(event) => setLimitsAt(event.nativeEvent.layout.y)}>
              <SectionTitle title={t('glanceMobile.limitsTitle')} />
            </View>
            <LimitsSection summary={summary} now={now} onHelp={() => setHelp(true)} />
            {running.length ? (
              <>
                <SectionTitle title={t('glanceMobile.runningTitle', { count: running.length })} note={t('glanceMobile.tapToPreview')} />
                <RunningList tasks={running} onSelect={(chosen) => setSheet({ task: chosen, reply: false })} />
              </>
            ) : !waiting.length && !refreshing ? (
              <View style={styles.idle}>
                <Text style={styles.idleTitle}>{t(online.length ? 'glanceMobile.noTasks' : 'glanceMobile.unknown')}</Text>
                <Text style={styles.note}>
                  {online.length ? t('glanceMobile.idleHosts', { names: online.map((h) => h.name).join(', ') }) : t('glanceMobile.offline')}
                </Text>
                {online.length ? (
                  <Pressable
                    accessibilityRole="button"
                    onPress={() => router.setParams({ view: 'new' })}
                    style={({ pressed }) => [styles.newButton, { backgroundColor: palette.accent }, pressed && styles.pressed]}
                  >
                    <Text style={[styles.newText, { color: palette.onAccent }]}>＋ {t('glanceMobile.newRequest')}</Text>
                  </Pressable>
                ) : null}
              </View>
            ) : null}
            <View onLayout={(event) => setUsageAt(event.nativeEvent.layout.y)}>
              <UsageFooter summary={summary} open={usageOpen} onToggle={setUsageOpen} />
            </View>
          </>
        )}
      </ScrollView>
      <TaskSheet
        key={sheet && JSON.stringify([sheet.task.hostId, sheet.task.id, sheet.task.kind])}
        task={sheet?.task}
        hosts={hosts}
        focusReply={!!sheet?.reply}
        onClose={() => setSheet(undefined)}
        onOpen={open}
        onChanged={refresh}
      />
      <LimitsHelpSheet visible={help} onClose={() => setHelp(false)} onRecheck={refresh} />
      <ActionListSheet
        visible={picker}
        title={t('glanceMobile.pickHost')}
        actions={online.map((host) => ({ id: host.id, label: host.name }))}
        busy={false}
        onSelect={(id) => router.push(hostPath(id))}
        onClose={() => setPicker(false)}
      />
    </>
  );
}

const makeStyles = (palette: Palette) => StyleSheet.create({
  content: { paddingTop: spacing.lg, paddingHorizontal: layout.gutter, gap: spacing.xl },
  note: { color: palette.textMuted, fontSize: 14, textAlign: 'center' },
  refresh: {
    borderRadius: 16, borderWidth: StyleSheet.hairlineWidth, borderColor: palette.border, backgroundColor: palette.surface,
    paddingHorizontal: spacing.xl, paddingVertical: spacing.md,
  },
  refreshText: { color: palette.textMuted, fontSize: 13, fontWeight: '700' },
  pressed: { opacity: 0.7 },
  idle: {
    alignItems: 'center', gap: spacing.lg, backgroundColor: palette.surface, borderRadius: 20, padding: spacing.xxl * 1.5,
    borderWidth: StyleSheet.hairlineWidth, borderColor: palette.border,
  },
  idleTitle: { color: palette.text, fontSize: 17, fontWeight: '800' },
  newButton: { height: 40, borderRadius: 20, paddingHorizontal: spacing.xxl * 1.25, alignItems: 'center', justifyContent: 'center', marginTop: spacing.md },
  newText: { fontSize: 14, fontWeight: '700' },
});

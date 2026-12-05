import { memo, useEffect, useMemo, useState } from 'react';
import { Pressable, RefreshControl, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { router, useLocalSearchParams } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import type { MobileLoop } from '@/api/types';
import { ApprovalCard, BotRow, ReportRow } from '@/components/bots';
import { Icon } from '@/components/icons';
import { LoopRow } from '@/components/loops';
import { StatusDot } from '@/components/status-dot';
import { BetaBadge, Button, EmptyState, ErrorBanner, ScreenTitle, SegmentedControl } from '@/components/ui';
import { groupByKind } from '@/lib/bots';
import { hasCapability } from '@/lib/capabilities';
import { t } from '@/lib/i18n';
import { LOOP_GROUP_KEYS, activeLoopCount, groupLoops, loopMatches, type LoopGroup } from '@/lib/loops';
import { refreshBots, useBotsStore, type HostBots } from '@/store/bots';
import { useDashboardStore } from '@/store/dashboard';
import { useHostsStore, type PairedHost } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { refreshLoops, useLoopsStore, type HostLoops } from '@/store/loops';
import { layout, radius, spacing, usePalette, useStyles, type Palette } from '@/theme';

type BotsView = 'bots' | 'reports' | 'loops';

const KIND_KEYS = {
  independent: 'bot.sidebar.otherBots',
  workspace: 'bot.sidebar.workspaceBots',
} as const;

/** One host's name over its part when several computers are paired (the 현황 tab's way). */
function HostHeader({ name }: { name: string }) {
  const styles = useStyles(makeStyles);
  return (
    <Text accessibilityRole="header" numberOfLines={1} style={styles.hostName}>
      {name}
    </Text>
  );
}

/** What stands in for a host's bots while there are none to draw: the update note, the error, loading or empty. */
function HostNote({ hostId, entry, name }: { hostId: string; entry: HostBots | undefined; name: string }) {
  const styles = useStyles(makeStyles);
  // The pane list's poll knows first when the computer cannot be reached.
  const pollError = useDashboardStore((store) => store.polls[hostId]?.error);
  if (entry?.unsupported) return <Text style={styles.note}>{t('phone.bots.update', { host: name })}</Text>;
  if (entry?.error && !entry.data) return <ErrorBanner message={entry.error} />;
  if (pollError && !entry?.data) return <ErrorBanner message={pollError} />;
  if (!entry?.data) return <Text style={styles.note}>{t('phone.bots.loading')}</Text>;
  return null;
}

/** One host's bots: 독립 봇 then 워크스페이스 봇, each in state order. */
function HostBotsSection({ host, name, several }: { host: PairedHost; name: string; several: boolean }) {
  const styles = useStyles(makeStyles);
  const entry = useBotsStore((store) => store.hosts[host.id]);
  const groups = useMemo(() => groupByKind(entry?.data?.bots ?? []), [entry?.data?.bots]);
  return (
    <View style={styles.section}>
      {several ? <HostHeader name={name} /> : null}
      <HostNote hostId={host.id} entry={entry} name={name} />
      {entry?.data && entry.error ? <ErrorBanner message={entry.error} /> : null}
      {entry?.data && groups.length === 0 ? <Text style={styles.note}>{t('phone.bots.empty.host')}</Text> : null}
      {groups.map((group) => (
        <View key={group.kind} style={styles.group}>
          <Text accessibilityRole="header" style={styles.groupTitle}>
            {t(KIND_KEYS[group.kind])}
          </Text>
          <View>
            {group.bots.map((bot, index) => (
              <BotRow key={bot.id} hostId={host.id} bot={bot} first={index === 0} last={index === group.bots.length - 1} />
            ))}
          </View>
        </View>
      ))}
    </View>
  );
}

/** One host's reports, the newest first; opening one marks it read. */
function HostReportsSection({ host, name, several }: { host: PairedHost; name: string; several: boolean }) {
  const styles = useStyles(makeStyles);
  const entry = useBotsStore((store) => store.hosts[host.id]);
  const reports = entry?.data?.reports ?? [];
  return (
    <View style={styles.section}>
      {several ? <HostHeader name={name} /> : null}
      <HostNote hostId={host.id} entry={entry} name={name} />
      {entry?.data && reports.length === 0 ? <Text style={styles.note}>{t('bot.report.empty')}</Text> : null}
      <View>
        {reports.map((report, index) => (
          <ReportRow key={report.id} hostId={host.id} report={report} first={index === 0} last={index === reports.length - 1} />
        ))}
      </View>
    </View>
  );
}

/** What stands in for a host's loops while there are none to draw: update note, error, loading, or disabled. */
function HostLoopsNote({ hostId, entry, name }: { hostId: string; entry: HostLoops | undefined; name: string }) {
  const styles = useStyles(makeStyles);
  const pollError = useDashboardStore((store) => store.polls[hostId]?.error);
  if (entry?.unsupported) return <Text style={styles.note}>{t('phone.loops.update', { host: name })}</Text>;
  if (entry?.error && !entry.data) return <ErrorBanner message={entry.error} />;
  if (pollError && !entry?.data) return <ErrorBanner message={pollError} />;
  if (!entry?.data) return <Text style={styles.note}>{t('phone.loops.loading')}</Text>;
  return null;
}

const GROUP_TONES: Record<LoopGroup, 'wait' | 'run' | 'done'> = {
  waiting: 'wait',
  running: 'run',
  finished: 'done',
  completed: 'done',
};

const EMPTY_LOOPS: readonly MobileLoop[] = [];

/** One host's loops grouped by waiting, running, finished with search, collapsible groups, and Start Loop button. */
const HostLoopsSection = memo(function HostLoopsSection({
  host,
  name,
  several,
  search,
}: {
  host: PairedHost;
  name: string;
  several: boolean;
  search: string;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const entry = useLoopsStore((store) => store.hosts[host.id]);
  const capabilities = useLiveStore((store) => store.capabilities[host.id]);
  const hasWorkspaces = useLiveStore((store) => (store.states[host.id]?.workspaces.length ?? 0) > 0);
  const [folded, setFolded] = useState<string[]>([]);
  const allLoops = entry?.data?.loops ?? EMPTY_LOOPS;
  const shown = useMemo(() => allLoops.filter((loop) => loopMatches(loop, search)), [allLoops, search]);
  const groups = useMemo(() => groupLoops(shown), [shown]);
  const canStart = hasCapability(capabilities, 'loopControl') && entry?.data?.enabled === true && hasWorkspaces;
  const toggleGroup = (key: string) =>
    setFolded((prev) => (prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key]));
  const searching = search.trim().length > 0;

  return (
    <View style={styles.section}>
      {several || canStart ? (
        <View style={styles.hostHeaderRow}>
          {several ? <HostHeader name={name} /> : null}
          <View style={styles.spacer} />
          {canStart ? (
            <Button
              compact
              tone="primary"
              label={`+ ${t('loop.ui.startButton')}`}
              onPress={() => router.push(`/host/${encodeURIComponent(host.id)}/loop/create`)}
            />
          ) : null}
        </View>
      ) : null}
      <HostLoopsNote hostId={host.id} entry={entry} name={name} />
      {entry?.data && entry.error ? <ErrorBanner message={entry.error} /> : null}
      {entry?.data && !entry.data.enabled && allLoops.length === 0 ? (
        <Text style={styles.note}>{t('phone.loops.disabled')}</Text>
      ) : entry?.data && allLoops.length === 0 ? (
        <Text style={styles.note}>{t('phone.loops.emptyHost')}</Text>
      ) : entry?.data && groups.length === 0 && search.trim().length > 0 ? (
        <Text style={styles.note}>{t('sidebar.noSearchResults')}</Text>
      ) : null}
      {groups.map((group) => {
        const isFolded = !searching && folded.includes(group.group);
        return (
          <View key={group.group} style={styles.group}>
            <Pressable
              accessibilityRole="button"
              accessibilityState={{ expanded: !isFolded }}
              onPress={() => toggleGroup(group.group)}
              style={({ pressed }) => [styles.groupHeader, pressed && styles.pressedSoft]}
            >
              <Icon name={isFolded ? 'chevronRight' : 'chevronDown'} color={palette.textFaint} size={13} strokeWidth={2.4} />
              <StatusDot tone={GROUP_TONES[group.group]} />
              <Text accessibilityRole="header" style={styles.groupTitleInline}>
                {t(LOOP_GROUP_KEYS[group.group])}
              </Text>
              <Text style={styles.groupCount}>{group.loops.length}</Text>
            </Pressable>
            {!isFolded ? (
              <View>
                {group.loops.map((loop, index) => (
                  <LoopRow
                    key={loop.id}
                    hostId={host.id}
                    loop={loop}
                    first={index === 0}
                    last={index === group.loops.length - 1}
                  />
                ))}
              </View>
            ) : null}
          </View>
        );
      })}
    </View>
  );
});

/**
 * "봇" (MC-107, beta): every paired computer's bots at once, as the desktop's 봇 tab lists them — the approvals waiting on top
 * (실행 / 건너뛰기), then per computer 독립 봇 and 워크스페이스 봇 with each bot's state, line and last report; 봇 알림 lists the
 * reports. A bot opens its own screen (its reports, 지금 실행, 재우기/깨우기, 창 열기). The tab badge counts the approvals and the
 * bots waiting.
 */
export default function BotsTab() {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const insets = useSafeAreaInsets();
  const params = useLocalSearchParams<{ view?: string }>();
  const hosts = useHostsStore((store) => store.hosts);
  const loaded = useHostsStore((store) => store.loaded);
  const states = useLiveStore((store) => store.states);
  const byHost = useBotsStore((store) => store.hosts);
  const loopsByHost = useLoopsStore((store) => store.hosts);
  const initialView: BotsView =
    params.view === 'reports' ? 'reports' : params.view === 'loops' ? 'loops' : 'bots';
  const [view, setView] = useState<BotsView>(initialView);
  const [loopSearch, setLoopSearch] = useState('');

  // A push about a report opens 봇 알림; one about an approval, bots; a link to loops opens 루프.
  useEffect(() => {
    if (params.view === 'reports' || params.view === 'bots' || params.view === 'loops') setView(params.view);
  }, [params.view]);

  const names = useMemo(
    () => Object.fromEntries(hosts.map((host) => [host.id, states[host.id]?.hostName || host.name])),
    [hosts, states],
  );
  const approvals = useMemo(
    () => hosts.flatMap((host) => (byHost[host.id]?.data?.approvals ?? []).map((approval) => ({ host, approval }))),
    [byHost, hosts],
  );
  const unread = useMemo(() => hosts.reduce((total, host) => total + (byHost[host.id]?.data?.unread ?? 0), 0), [byHost, hosts]);
  const activeLoops = useMemo(
    () => hosts.reduce((total, host) => total + activeLoopCount(loopsByHost[host.id]?.data), 0),
    [hosts, loopsByHost],
  );
  const totalLoops = useMemo(
    () => hosts.reduce((total, host) => total + (loopsByHost[host.id]?.data?.loops.length ?? 0), 0),
    [hosts, loopsByHost],
  );
  const [pullingLoops, setPullingLoops] = useState(false);
  const loopsLoading = hosts.some((host) => loopsByHost[host.id]?.loading === true);
  const botsLoading = hosts.some((host) => byHost[host.id]?.loading === true);
  useEffect(() => {
    if (pullingLoops && !loopsLoading) setPullingLoops(false);
  }, [loopsLoading, pullingLoops]);
  const refreshing = view === 'loops' ? pullingLoops : botsLoading;
  const several = hosts.length > 1;

  return (
    <View style={styles.screen}>
      <ScrollView
        contentContainerStyle={[styles.content, { paddingTop: insets.top + spacing.sm, paddingBottom: spacing.xxl }]}
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="on-drag"
        refreshControl={
          <RefreshControl
            refreshing={refreshing}
            tintColor={palette.accent}
            onRefresh={() => {
              if (view === 'loops') setPullingLoops(true);
              hosts.forEach((host) => {
                if (view === 'loops') refreshLoops(host.id);
                else refreshBots(host.id);
              });
            }}
          />
        }
      >
        <View style={styles.titleRow}>
          <ScreenTitle title={t('phone.bots.title')} />
          {/* MC-244: bots are still a beta; loops (official from 0.7.0) are not, so the badge leaves with the loops view. */}
          {view === 'loops' ? null : <BetaBadge />}
        </View>
        {hosts.length > 0 ? (
          <SegmentedControl
            options={[
              { id: 'bots', label: t('phone.bots.view.bots') },
              {
                id: 'reports',
                label: unread > 0 ? t('phone.bots.view.reportsCount', { count: unread }) : t('phone.bots.view.reports'),
              },
              {
                id: 'loops',
                label: activeLoops > 0 ? t('phone.loops.view.loopsCount', { count: activeLoops }) : t('loop.ui.tab'),
              },
            ]}
            value={view}
            onChange={setView}
          />
        ) : null}

        {view === 'bots' && approvals.length > 0 ? (
          <View style={styles.section} testID="bot-approvals">
            <Text accessibilityRole="header" style={styles.groupTitle}>
              {t('automation.approvals.title')}
            </Text>
            {approvals.map(({ host, approval }) => (
              <View key={`${host.id}:${approval.id}`} style={styles.approval}>
                {several ? <Text style={styles.approvalHost}>{names[host.id]}</Text> : null}
                <ApprovalCard hostId={host.id} hostName={names[host.id] ?? host.name} approval={approval} />
              </View>
            ))}
          </View>
        ) : null}

        {hosts.length === 0 ? (
          loaded ? (
            <EmptyState
              title={t('phone.hosts.empty.title')}
              description={t('phone.bots.empty.description')}
              icon="bots"
              action={{ label: t('phone.hosts.addHost'), onPress: () => router.push('/pair') }}
            />
          ) : null
        ) : view === 'bots' ? (
          hosts.map((host) => <HostBotsSection key={host.id} host={host} name={names[host.id] ?? host.name} several={several} />)
        ) : view === 'reports' ? (
          hosts.map((host) => (
            <HostReportsSection key={host.id} host={host} name={names[host.id] ?? host.name} several={several} />
          ))
        ) : (
          <>
            {totalLoops > 0 ? (
              <View style={styles.searchWrap}>
                <TextInput
                  testID="loops-search-input"
                  style={styles.searchInput}
                  value={loopSearch}
                  onChangeText={setLoopSearch}
                  placeholder={t('phone.loops.searchPlaceholder')}
                  placeholderTextColor={palette.textFaint}
                  accessibilityLabel={t('phone.loops.searchPlaceholder')}
                  autoCapitalize="none"
                  autoCorrect={false}
                />
                {loopSearch.length > 0 ? (
                  <Pressable
                    testID="loops-search-clear"
                    accessibilityRole="button"
                    accessibilityLabel={t('common.close')}
                    hitSlop={spacing.md}
                    onPress={() => setLoopSearch('')}
                    style={({ pressed }) => [styles.searchClear, pressed && styles.pressedSoft]}
                  >
                    <Icon name="close" color={palette.textMuted} size={15} />
                  </Pressable>
                ) : null}
              </View>
            ) : null}
            {hosts.map((host) => (
              <HostLoopsSection
                key={host.id}
                host={host}
                name={names[host.id] ?? host.name}
                several={several}
                search={loopSearch}
              />
            ))}
          </>
        )}
      </ScrollView>
    </View>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    screen: { backgroundColor: palette.background, flex: 1 },
    content: { gap: spacing.lg, paddingHorizontal: layout.gutter },
    titleRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    section: { gap: spacing.md, marginTop: spacing.sm },
    group: { gap: spacing.sm },
    groupTitle: {
      color: palette.textFaint,
      fontSize: 12,
      fontWeight: '700',
      letterSpacing: 0.3,
      paddingHorizontal: spacing.xs,
      paddingTop: spacing.md,
    },
    groupHeader: {
      alignItems: 'center',
      flexDirection: 'row',
      gap: spacing.sm,
      paddingHorizontal: spacing.xs,
      paddingTop: spacing.md,
    },
    groupTitleInline: {
      color: palette.textFaint,
      fontSize: 12,
      fontWeight: '700',
      letterSpacing: 0.3,
    },
    groupCount: { color: palette.textFaint, fontSize: 11.5, fontWeight: '600' },
    hostHeaderRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    spacer: { flex: 1 },
    pressedSoft: { opacity: 0.72 },
    searchWrap: {
      alignItems: 'center',
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.sm,
      paddingHorizontal: spacing.lg,
    },
    searchInput: {
      color: palette.text,
      flex: 1,
      fontSize: 13.5,
      paddingVertical: spacing.md,
    },
    searchClear: { padding: spacing.xs },
    hostName: { color: palette.text, fontSize: 18, fontWeight: '700', paddingHorizontal: spacing.xs },
    note: { color: palette.textMuted, fontSize: 13.5, lineHeight: 19, paddingHorizontal: spacing.xs },
    approval: { gap: spacing.sm },
    approvalHost: { color: palette.textMuted, fontSize: 12.5, fontWeight: '600', paddingHorizontal: spacing.xs },
  });

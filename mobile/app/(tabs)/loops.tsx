import { memo, useEffect, useMemo, useState } from 'react';
import { Pressable, RefreshControl, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { router } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import type { MobileLoop } from '@/api/types';
import { Icon } from '@/components/icons';
import { LoopRow } from '@/components/loops';
import { StatusDot } from '@/components/status-dot';
import { StoredNote } from '@/components/stored-note';
import { Button, EmptyState, ErrorBanner, ScreenTitle } from '@/components/ui';
import { useShownLoops, useShownLoopsByHost, useShownStates } from '@/hooks/use-stored';
import { hasCapability } from '@/lib/capabilities';
import { t } from '@/lib/i18n';
import {
  LOOP_GROUP_KEYS,
  activeLoopCount,
  groupLoops,
  loopMatches,
  waitingLoopCount,
  type LoopGroup,
} from '@/lib/loops';
import { useDashboardStore } from '@/store/dashboard';
import { useHostsStore, type PairedHost } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { refreshLoops, useLoopsStore, type HostLoops } from '@/store/loops';
import { layout, radius, spacing, usePalette, useStyles, type Palette } from '@/theme';

/** One host's name over its part when several computers are paired (the 현황 tab's way). */
function HostHeader({ name }: { name: string }) {
  const styles = useStyles(makeStyles);
  return (
    <Text accessibilityRole="header" numberOfLines={1} style={styles.hostName}>
      {name}
    </Text>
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
  const entry = useShownLoops(host.id);
  const capabilities = useLiveStore((store) => store.capabilities[host.id]);
  const hasWorkspaces = useLiveStore((store) => (store.states[host.id]?.workspaces.length ?? 0) > 0);
  const [folded, setFolded] = useState<string[]>([]);
  const allLoops = entry?.data?.loops ?? EMPTY_LOOPS;
  const shown = useMemo(() => allLoops.filter((loop) => loopMatches(loop, search)), [allLoops, search]);
  const groups = useMemo(() => groupLoops(shown), [shown]);
  const canStart = hasCapability(capabilities, 'loopControl') && entry?.data?.enabled === true && entry.storedAt === undefined && hasWorkspaces;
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
      <StoredNote at={entry?.storedAt} inset={spacing.xs} />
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
                    storedAt={entry?.storedAt}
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
 * "루프" (MC-255): every paired computer's loops at once — waiting, running, finished and completed, each group
 * foldable, with search and 루프 시작 per computer. A loop opens its own screen (its report, rounds, merge step).
 * The tab used to be a view inside 봇; loops are official and bots are still a beta, so loops got the bar's tab.
 */
export default function LoopsTab() {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const insets = useSafeAreaInsets();
  const hosts = useHostsStore((store) => store.hosts);
  const loaded = useHostsStore((store) => store.loaded);
  const states = useShownStates();
  const shownByHost = useShownLoopsByHost();
  const loopsByHost = useLoopsStore((store) => store.hosts);
  const [search, setSearch] = useState('');

  const names = useMemo(
    () => Object.fromEntries(hosts.map((host) => [host.id, states[host.id]?.hostName || host.name])),
    [hosts, states],
  );
  const active = useMemo(
    () => hosts.reduce((total, host) => total + activeLoopCount(loopsByHost[host.id]?.data), 0),
    [hosts, loopsByHost],
  );
  const waiting = useMemo(
    () => hosts.reduce((total, host) => total + waitingLoopCount(loopsByHost[host.id]?.data), 0),
    [hosts, loopsByHost],
  );
  const totalLoops = useMemo(
    () => hosts.reduce((total, host) => total + (shownByHost[host.id]?.data?.loops.length ?? 0), 0),
    [hosts, shownByHost],
  );
  const [pulling, setPulling] = useState(false);
  const loading = hosts.some((host) => loopsByHost[host.id]?.loading === true);
  useEffect(() => {
    if (pulling && !loading) setPulling(false);
  }, [loading, pulling]);
  const several = hosts.length > 1;
  const summary = [
    active > 0 ? t('phone.loops.dashboardSummary', { active }) : '',
    waiting > 0 ? t('phone.loops.dashboardWaiting', { count: waiting }) : '',
  ].filter(Boolean);

  return (
    <View style={styles.screen}>
      <ScrollView
        contentContainerStyle={[styles.content, { paddingTop: insets.top + spacing.sm, paddingBottom: spacing.xxl }]}
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="on-drag"
        refreshControl={
          <RefreshControl
            refreshing={pulling}
            tintColor={palette.accent}
            onRefresh={() => {
              setPulling(true);
              hosts.forEach((host) => refreshLoops(host.id));
            }}
          />
        }
      >
        <ScreenTitle title={t('loop.ui.tab')} />
        {summary.length > 0 ? (
          <View style={styles.summary} testID="loops-summary">
            <StatusDot tone={waiting > 0 ? 'wait' : 'run'} />
            <Text numberOfLines={1} style={styles.summaryText}>
              {summary.join(' · ')}
            </Text>
          </View>
        ) : null}

        {hosts.length === 0 ? (
          loaded ? (
            <EmptyState
              title={t('phone.hosts.empty.title')}
              description={t('phone.loops.emptyDescription')}
              icon="loops"
              action={{ label: t('phone.hosts.addHost'), onPress: () => router.push('/pair') }}
            />
          ) : null
        ) : (
          <>
            {totalLoops > 0 ? (
              <View style={styles.searchWrap}>
                <TextInput
                  testID="loops-search-input"
                  style={styles.searchInput}
                  value={search}
                  onChangeText={setSearch}
                  placeholder={t('phone.loops.searchPlaceholder')}
                  placeholderTextColor={palette.textFaint}
                  accessibilityLabel={t('phone.loops.searchPlaceholder')}
                  autoCapitalize="none"
                  autoCorrect={false}
                />
                {search.length > 0 ? (
                  <Pressable
                    testID="loops-search-clear"
                    accessibilityRole="button"
                    accessibilityLabel={t('common.close')}
                    hitSlop={spacing.md}
                    onPress={() => setSearch('')}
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
                search={search}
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
    summary: { alignItems: 'center', flexDirection: 'row', gap: spacing.sm, paddingHorizontal: spacing.xs },
    summaryText: { color: palette.textMuted, flexShrink: 1, fontSize: 13, fontWeight: '600' },
    section: { gap: spacing.md, marginTop: spacing.sm },
    group: { gap: spacing.sm },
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
  });

import { useCallback, useEffect, useMemo, useState } from 'react';
import { Pressable, RefreshControl, ScrollView, StyleSheet, Text, View } from 'react-native';
import { Stack, useLocalSearchParams } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { describeError } from '@/api/client';
import type { DiskCleanupApplied, DiskCleanupRow, DiskCleanupScan } from '@/api/types';
import { Button, EmptyState, ErrorBanner } from '@/components/ui';
import { choosable, cleanupAge, formatBytes, initialChoice, losesWork, toRemove } from '@/lib/disk-cleanup';
import { t } from '@/lib/i18n';
import { useHostClient } from '@/store/live';
import { showToast } from '@/store/toast';
import { radius, spacing, useStyles, type Palette } from '@/theme';

/**
 * GitHub #101: the desktop's disk cleanup on the phone, the same rows and rules as its window (`/m1/disk-cleanup`): worktrees
 * that may go and build caches, each with its size and last use. Pin what stays, pick what goes, clean up once; then how much
 * was freed, and an offer to ask the panes whose delegation was refused for low disk to try again. The low-disk push opens it.
 */
export default function DiskCleanupScreen() {
  const styles = useStyles(makeStyles);
  const insets = useSafeAreaInsets();
  const { hostId } = useLocalSearchParams<{ hostId: string }>();
  const client = useHostClient(hostId);
  const [scan, setScan] = useState<DiskCleanupScan | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [applying, setApplying] = useState(false);
  const [applied, setApplied] = useState<DiskCleanupApplied | null>(null);
  const [retried, setRetried] = useState(false);
  const [now, setNow] = useState(() => Date.now());

  const load = useCallback(() => {
    if (!client) return;
    setLoading(true);
    setError(null);
    setApplied(null);
    setRetried(false);
    client
      .diskCleanupScan()
      .then((value) => {
        setScan(value);
        setChosen(initialChoice(value.rows));
        setNow(Date.now());
      })
      .catch((reason: unknown) => setError(describeError(reason)))
      .finally(() => setLoading(false));
  }, [client]);
  useEffect(load, [load]);

  const rows = useMemo(() => scan?.rows ?? [], [scan]);
  const going = useMemo(() => toRemove(rows, chosen), [rows, chosen]);
  const total = going.reduce((sum, row) => sum + row.bytes, 0);

  const toggle = (row: DiskCleanupRow) => {
    if (!choosable(row)) return;
    setChosen((current) => {
      const next = new Set(current);
      if (next.has(row.id)) next.delete(row.id);
      else next.add(row.id);
      return next;
    });
  };
  const pin = (row: DiskCleanupRow) => {
    if (!client) return;
    const pinned = !row.pinned;
    client.diskCleanupPin(row.id, pinned).catch((reason: unknown) => showToast(describeError(reason), 'error'));
    setScan((current) =>
      current ? { ...current, rows: current.rows.map((r) => (r.id === row.id ? { ...r, pinned } : r)) } : current,
    );
    if (pinned) {
      setChosen((current) => {
        const next = new Set(current);
        next.delete(row.id);
        return next;
      });
    }
  };
  const apply = () => {
    if (!client || going.length === 0 || applying) return;
    setApplying(true);
    client
      .diskCleanupApply(going.map((row) => row.id))
      .then(setApplied)
      .catch((reason: unknown) => showToast(describeError(reason), 'error'))
      .finally(() => setApplying(false));
  };
  const retry = () => {
    if (!client) return;
    client
      .diskCleanupRetry()
      .then((value) => {
        setRetried(true);
        showToast(t('diskCleanup.retried', { count: value.asked }), 'success');
      })
      .catch((reason: unknown) => showToast(describeError(reason), 'error'));
  };

  const title = t('diskCleanup.title');
  if (applied) {
    return (
      <View style={styles.screen}>
        <Stack.Screen options={{ title }} />
        <ScrollView contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + spacing.xl }]}>
          <Text style={styles.summary}>
            {t('diskCleanup.done', {
              size: formatBytes(applied.freed),
              free: typeof applied.free === 'number' ? formatBytes(applied.free) : '—',
            })}
          </Text>
          {typeof applied.free === 'number' && applied.free < applied.minimum ? (
            <Text style={styles.warning}>{t('diskCleanup.stillLow', { minimum: formatBytes(applied.minimum) })}</Text>
          ) : null}
          {applied.failed.length > 0 ? (
            <View style={styles.block}>
              <Text style={styles.text}>{t('diskCleanup.failed', { count: applied.failed.length })}</Text>
              {applied.failed.map((f) => (
                <Text key={f.id} style={styles.muted}>{`${f.title} · ${f.reason}`}</Text>
              ))}
            </View>
          ) : null}
          {applied.retry > 0 && !retried ? (
            <View style={styles.block}>
              <Text style={styles.text}>{t('diskCleanup.retryQuestion', { count: applied.retry })}</Text>
              <Button tone="primary" label={t('diskCleanup.retry')} onPress={retry} />
            </View>
          ) : null}
          <Button label={t('diskCleanup.again')} onPress={load} />
        </ScrollView>
      </View>
    );
  }

  return (
    <View style={styles.screen}>
      <Stack.Screen options={{ title }} />
      {error ? <ErrorBanner message={error} /> : null}
      <ScrollView
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + spacing.xl }]}
        refreshControl={<RefreshControl refreshing={loading} onRefresh={load} />}
      >
        {scan && typeof scan.free === 'number' ? (
          <Text style={styles.muted}>
            {t('diskCleanup.summary', { free: formatBytes(scan.free), minimum: formatBytes(scan.minimum) })}
          </Text>
        ) : null}
        {scan && !scan.available ? <EmptyState title={t('diskCleanup.error.unavailable')} /> : null}
        {scan && scan.available && rows.length === 0 ? <EmptyState title={t('diskCleanup.empty')} /> : null}
        {losesWork(going) ? <Text style={styles.warning}>{t('diskCleanup.losesWork')}</Text> : null}
        {rows.map((row) => (
          <CleanupRowView key={row.id} row={row} chosen={chosen} now={now} toggle={toggle} pin={pin} />
        ))}
      </ScrollView>
      {rows.length > 0 ? (
        <View style={[styles.footer, { paddingBottom: insets.bottom + spacing.sm }]}>
          <Text style={styles.text}>{t('diskCleanup.selected', { count: going.length, size: formatBytes(total) })}</Text>
          <Button
            tone={losesWork(going) ? 'danger' : 'primary'}
            label={applying ? t('diskCleanup.applying') : t('diskCleanup.apply')}
            busy={applying}
            disabled={going.length === 0}
            onPress={apply}
          />
        </View>
      ) : null}
    </View>
  );
}

function CleanupRowView({
  row,
  chosen,
  now,
  toggle,
  pin,
}: {
  row: DiskCleanupRow;
  chosen: ReadonlySet<string>;
  now: number;
  toggle: (row: DiskCleanupRow) => void;
  pin: (row: DiskCleanupRow) => void;
}) {
  const styles = useStyles(makeStyles);
  const withParent = row.kind === 'cache' && !!row.parent && chosen.has(row.parent);
  const checked = withParent || (chosen.has(row.id) && choosable(row));
  const used = cleanupAge(row.lastUsed, now);
  const detail = row.kind === 'child' && row.detail ? t('diskCleanup.state.' + row.detail) : row.detail;
  const flags = [
    row.uncommitted ? t('diskCleanup.flag.uncommitted') : '',
    row.unmerged ? t('diskCleanup.flag.unmerged') : '',
    row.busy ? t('diskCleanup.flag.busy') : '',
  ].filter(Boolean);
  const line = [
    t('diskCleanup.kind.' + row.kind),
    detail,
    used ? t('diskCleanup.lastUsed', { when: t(used.key, { count: used.count }) }) : '',
    withParent ? t('diskCleanup.withWorktree') : '',
  ]
    .filter(Boolean)
    .join(' · ');
  return (
    <View style={[styles.row, row.pinned && styles.rowPinned]}>
      <Pressable
        accessibilityRole="checkbox"
        accessibilityState={{ checked, disabled: !choosable(row) || withParent }}
        accessibilityLabel={row.title}
        disabled={!choosable(row) || withParent}
        onPress={() => toggle(row)}
        style={styles.rowMain}
      >
        <View style={[styles.box, checked && styles.boxChecked]}>{checked ? <Text style={styles.tick}>✓</Text> : null}</View>
        <View style={styles.rowText}>
          <Text numberOfLines={1} style={styles.title}>
            {row.title}
          </Text>
          <Text numberOfLines={2} style={styles.muted}>
            {line}
          </Text>
          {flags.length > 0 ? <Text style={styles.flag}>{flags.join(' · ')}</Text> : null}
        </View>
        <Text style={styles.size}>{formatBytes(row.bytes)}</Text>
      </Pressable>
      <Button
        compact
        tone={row.pinned ? 'primary' : 'ghost'}
        label={row.pinned ? t('diskCleanup.unpin') : t('diskCleanup.pin')}
        onPress={() => pin(row)}
      />
    </View>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    screen: { backgroundColor: palette.background, flex: 1 },
    content: { gap: spacing.sm, padding: spacing.lg },
    summary: { color: palette.text, fontSize: 15, fontWeight: '600', lineHeight: 21 },
    text: { color: palette.text, fontSize: 13, lineHeight: 18 },
    muted: { color: palette.textMuted, fontSize: 12, lineHeight: 17 },
    warning: { color: palette.danger, fontSize: 12, lineHeight: 17 },
    flag: { color: palette.warning, fontSize: 12, lineHeight: 17 },
    block: { gap: spacing.sm },
    row: {
      alignItems: 'center',
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.sm,
      padding: spacing.md,
    },
    rowPinned: { opacity: 0.7 },
    rowMain: { alignItems: 'center', flex: 1, flexDirection: 'row', gap: spacing.sm },
    rowText: { flex: 1, gap: spacing.xs },
    title: { color: palette.text, fontSize: 14, fontWeight: '600' },
    size: { color: palette.text, fontSize: 13, fontVariant: ['tabular-nums'] },
    box: {
      alignItems: 'center',
      borderColor: palette.border,
      borderRadius: 4,
      borderWidth: 1.5,
      height: 20,
      justifyContent: 'center',
      width: 20,
    },
    boxChecked: { backgroundColor: palette.accent, borderColor: palette.accent },
    tick: { color: palette.onAccent, fontSize: 13, fontWeight: '700' },
    footer: {
      alignItems: 'center',
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderTopWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.md,
      justifyContent: 'space-between',
      paddingHorizontal: spacing.lg,
      paddingTop: spacing.sm,
    },
  });

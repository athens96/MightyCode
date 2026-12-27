import { useState } from 'react';
import { Pressable, SectionList, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { workText } from '@/api/my-work';
import { ApprovalCard } from '@/components/bots';
import { Icon } from '@/components/icons';
import { MyWork } from '@/components/my-work';
import { openSession } from '@/components/host-workspaces';
import { ROW_GAP, ROW_GLYPH, ROW_PADDING, ROW_TEXT_INSET, ageText } from '@/components/session-card';
import { StatusGlyph } from '@/components/status-glyph';
import { StoredNote } from '@/components/stored-note';
import { EmptyState, ScreenTitle } from '@/components/ui';
import { WebApprovalRow } from '@/components/web-approval';
import { useNow } from '@/hooks/use-now';
import { useMyWork, type BotRequest } from '@/hooks/use-my-work';
import { useOldestStoredAt } from '@/hooks/use-stored';
import {
  displayStatus,
  sessionTone,
  type AttentionItem,
  type AttentionReason,
} from '@/lib/dashboard';
import { t } from '@/lib/i18n';
import { waitLabel } from '@/lib/session-row';
import { useHostsStore } from '@/store/hosts';
import { useWebApprovalsStore } from '@/store/web-approvals';
import { layout, spacing, toneColors, useStyles, usePalette, type Palette } from '@/theme';

const REASON_KEYS: Record<AttentionReason, string> = {
  question: 'phone.alerts.reason.question',
  permission: 'phone.alerts.reason.permission',
  error: 'phone.alerts.reason.error',
  finished: 'phone.alerts.reason.finished',
};

/**
 * One pane in a section's list, drawn as the session rows are (concept A): the status
 * glyph, the title, both pending counts or the result, then the host and age.
 * The section's rows read as one rounded list.
 */
function AlertRow({ item, first, last }: { item: AttentionItem; first: boolean; last: boolean }) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const colors = toneColors(palette, sessionTone(item.session));
  const title = item.session.title || t('phone.card.untitled');
  const now = useNow(60_000);
  const age = ageText(item.session.updatedAt, now);
  const ask = waitLabel(item.session);
  const reason = ask ?? t(REASON_KEYS[item.reason]);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={t('phone.alerts.rowLabel', { title, reason, host: item.hostName })}
      accessibilityHint={ask ? t(REASON_KEYS[item.reason]) : undefined}
      onPress={() => openSession(item.hostId, item.session)}
      style={({ pressed }) => [
        styles.row,
        first && styles.first,
        last && styles.last,
        pressed && styles.pressed,
      ]}
    >
      {first ? null : <View style={styles.rule} />}
      <View style={styles.glyph}>
        <StatusGlyph status={displayStatus(item.session)} kind={item.session.kind} size={ROW_GLYPH} decorative />
      </View>
      <View style={styles.body}>
        <Text numberOfLines={1} style={styles.rowTitle}>
          {title}
        </Text>
        <Text style={[styles.reason, { color: colors.ink }]}>
          {reason}
        </Text>
        <Text numberOfLines={1} style={styles.meta}>
          {age ? `${item.hostName} · ${age}` : item.hostName}
        </Text>
      </View>
      <Icon name="chevronRight" color={palette.textFaint} size={16} />
    </Pressable>
  );
}

/** Opening the row only reveals this approval. Another one never inherits its buttons. */
function BotRow({ request }: { request: BotRequest }) {
  const styles = useStyles(makeStyles);
  const [open, setOpen] = useState(false);
  const { hostId, hostName, approval } = request;
  return (
    <View style={styles.bot}>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        onPress={() => setOpen((value) => !value)}
        style={({ pressed }) => [styles.row, styles.first, styles.last, pressed && styles.pressed]}
      >
        <View style={styles.body}>
          <Text style={styles.rowTitle}>{approval.title || approval.subject}</Text>
          <Text style={styles.meta}>{hostName} · {approval.rule}</Text>
        </View>
        <Icon name={open ? 'chevronDown' : 'chevronRight'} color={styles.meta.color} size={16} />
      </Pressable>
      {open && <ApprovalCard hostId={hostId} hostName={hostName} approval={approval} />}
    </View>
  );
}

export default function AlertsTab() {
  const styles = useStyles(makeStyles);
  const insets = useSafeAreaInsets();
  const hosts = useHostsStore((store) => store.hosts);
  const hasBrowser = useWebApprovalsStore((store) => hosts.some(({ id }) => !!store.waiting[id]));
  const work = useMyWork();
  const storedAt = useOldestStoredAt();
  const word = workText(t);
  const sections = [
    { key: 'action', title: t('phone.alerts.section.action'), data: work.action },
    { key: 'bots', title: word.bots(work.approvals.length), data: work.approvals },
    { key: 'outcome', title: t('phone.alerts.section.outcome'), data: work.outcome },
  ].filter((section) => section.data.length > 0);

  return (
    <SectionList<AttentionItem | BotRequest>
      style={styles.screen}
      contentContainerStyle={[
        styles.content,
        { paddingTop: insets.top + spacing.md, paddingBottom: spacing.xxl },
      ]}
      sections={sections}
      keyExtractor={(item) => item.key}
      renderItem={({ item, index, section }) => 'approval' in item ? (
        <BotRow key={item.key} request={item} />
      ) : (
        <AlertRow item={item} first={index === 0} last={index === section.data.length - 1} />
      )}
      renderSectionHeader={({ section }) => (
        <Text accessibilityRole="header" accessibilityHint={section.key === 'outcome' ? section.title : undefined} style={styles.sectionTitle}>
          {section.key === 'outcome' ? word.results(section.data.length) : section.title}
        </Text>
      )}
      stickySectionHeadersEnabled={false}
      ListHeaderComponent={
        <>
          <ScreenTitle title={t('phone.tabs.alerts')} style={styles.title} />
          <StoredNote at={storedAt} />
          {hosts.length > 0 && <MyWork work={work} />}
          {/* A new browser's card closed without an answer is still here while it waits (MC-393). */}
          {hosts.map((host) => (
            <WebApprovalRow key={host.id} hostId={host.id} />
          ))}
        </>
      }
      ListEmptyComponent={work.checking.length > 0 || hasBrowser ? null :
        <EmptyState
          title={t('phone.alerts.empty.title')}
          description={t('phone.alerts.empty.description')}
          icon="alerts"
        />
      }
    />
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    screen: { backgroundColor: palette.background, flex: 1 },
    content: { paddingHorizontal: layout.gutter },
    title: { marginBottom: spacing.sm },
    sectionTitle: {
      color: palette.textFaint,
      fontSize: 12,
      fontWeight: '700',
      letterSpacing: 0.3,
      paddingBottom: spacing.sm,
      paddingHorizontal: spacing.xs,
      paddingTop: spacing.md,
    },
    row: {
      alignItems: 'flex-start',
      backgroundColor: palette.surface,
      flexDirection: 'row',
      gap: ROW_GAP,
      paddingHorizontal: ROW_PADDING,
      paddingVertical: spacing.md,
    },
    first: { borderTopLeftRadius: 18, borderTopRightRadius: 18 },
    last: { borderBottomLeftRadius: 18, borderBottomRightRadius: 18 },
    pressed: { backgroundColor: palette.surfaceRaised },
    rule: {
      backgroundColor: palette.border,
      height: 1,
      left: ROW_TEXT_INSET,
      position: 'absolute',
      right: 0,
      top: 0,
    },
    glyph: { marginTop: 1 },
    body: { flex: 1, gap: 1, minWidth: 0 },
    rowTitle: { color: palette.text, fontSize: 15, fontWeight: '600', lineHeight: 20 },
    reason: { fontSize: 12.5, fontWeight: '600', lineHeight: 17 },
    meta: { color: palette.textMuted, fontSize: 12.5, lineHeight: 17 },
    bot: { gap: spacing.sm, marginBottom: spacing.sm },
  });

import { useLayoutEffect, useRef, useState } from 'react';
import { Linking, Pressable, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import { describeError } from '@/api/client';
import type { MobileBot, MobileBotApproval, MobileBotReport } from '@/api/types';
import { ageText } from '@/components/session-card';
import { ConfirmDialog } from '@/components/sheets';
import { StoredNote } from '@/components/stored-note';
import { StatusDot } from '@/components/status-dot';
import { Button } from '@/components/ui';
import { useNow } from '@/hooks/use-now';
import { useBotsClient, useShownBots, useShownState } from '@/hooks/use-stored';
import {
  BOT_STATE_KEYS,
  REPORT_STATUS_KEYS,
  botTone,
  openableLink,
  parseRerunPreview,
  reportTone,
  rerunAsk,
  statusLine,
  timeWords,
  type RerunAsk,
} from '@/lib/bots';
import { useCapabilities } from '@/hooks/use-capabilities';
import { hasCapability } from '@/lib/capabilities';
import { activityOf, clockWords, receivedNote, reportParts, reportPlace, resultKind } from '@/lib/bot-report-view';
import { language, t } from '@/lib/i18n';
import { refreshBots, useBotsStore } from '@/store/bots';
import { useDashboardStore } from '@/store/dashboard';
import { useHostsStore } from '@/store/hosts';
import { showToast } from '@/store/toast';
import { radius, spacing, toneColors, useStyles, usePalette, type Palette } from '@/theme';

/** A rounded list's corner radius (the alerts tab's rows). */
const LIST_RADIUS = 18;

/** The small unread mark: a circular dot (the desktop's `.report-card-unread`), never a coloured edge. */
export function UnreadDot({ label }: { label?: string }) {
  const styles = useStyles(makeStyles);
  return (
    <View
      accessible={label !== undefined}
      accessibilityLabel={label}
      importantForAccessibility={label ? 'yes' : 'no-hide-descendants'}
      style={styles.unread}
    />
  );
}

/** The computer's name as the phone shows it (the name it gives itself, else the pairing's). */
export function useHostName(hostId: string): string {
  const live = useShownState(hostId).state?.hostName;
  const paired = useHostsStore((store) => store.hosts.find((host) => host.id === hostId)?.name);
  return live || paired || '';
}

/**
 * MC-443: while the computer cannot be reached, what is shown is what came last: says from which computer and when it came. Draws
 * nothing while connected or before anything came. What was kept from an earlier run says so instead (MC-545).
 */
export function ReceivedNote({ hostId, hostName }: { hostId: string; hostName?: string }) {
  const styles = useStyles(makeStyles);
  const named = useHostName(hostId);
  const entry = useShownBots(hostId);
  const pollError = useDashboardStore((store) => store.polls[hostId]?.error);
  const now = useNow(60_000);
  const note = entry?.data
    ? receivedNote(entry.receivedAt, Boolean(entry.error || pollError), hostName || named, now, t, language())
    : undefined;
  if (entry?.storedAt !== undefined) return <StoredNote at={entry.storedAt} />;
  if (!note) return null;
  return (
    <Text accessibilityRole="text" style={styles.received} testID="bots-received">
      {note}
    </Text>
  );
}

/** Opens the bot's pane on its host (the existing pane screen). */
export function openBotPane(hostId: string, paneId: string): void {
  router.push(`/host/${hostId}/session/${paneId}`);
}

/**
 * One bot as a row: the state dot and word, @name with its workspace tag, the one line saying what it is doing (its next run in
 * words), and its last report's line with an unread dot. Tapping it opens the bot.
 */
export function BotRow({
  hostId,
  bot,
  first,
  last,
}: {
  hostId: string;
  bot: MobileBot;
  first: boolean;
  last: boolean;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const now = useNow(60_000);
  const tone = botTone(bot.state);
  const word = t(BOT_STATE_KEYS[bot.state]);
  const line = statusLine(bot, timeWords(bot.nextRun, new Date(now), language(), t), t);
  const report = bot.report;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={t('phone.bots.rowLabel', { handle: bot.handle, state: word, line })}
      onPress={() => router.push(`/host/${hostId}/bot/${encodeURIComponent(bot.id)}`)}
      style={({ pressed }) => [styles.row, first && styles.first, last && styles.last, pressed && styles.pressed]}
    >
      {first ? null : <View style={styles.rule} />}
      <View style={styles.dotWrap}>
        <StatusDot tone={tone} />
      </View>
      <View style={styles.body}>
        <View style={styles.headLine}>
          <Text numberOfLines={1} style={styles.handle}>
            @{bot.handle}
          </Text>
          {bot.kind === 'workspace' && bot.workspace ? (
            <View style={styles.tag}>
              <Text numberOfLines={1} style={styles.tagText}>
                {bot.workspace}
              </Text>
            </View>
          ) : null}
          <View style={styles.spacer} />
          <Text style={[styles.stateWord, { color: toneColors(palette, tone).ink }]}>{word}</Text>
        </View>
        {line ? (
          <Text numberOfLines={1} style={styles.line}>
            {line}
          </Text>
        ) : null}
        {report ? (
          <View style={styles.reportLine}>
            {report.unread ? <UnreadDot label={t('bot.report.unread')} /> : null}
            <Text numberOfLines={1} style={[styles.reportText, report.unread && styles.reportTextUnread]}>
              {t(REPORT_STATUS_KEYS[report.status])}
              {report.summary ? ` · ${report.summary}` : ''}
            </Text>
          </View>
        ) : null}
      </View>
    </Pressable>
  );
}

/**
 * MC-183: the emergency stop for one computer's bots: 모두 멈춤 (and the runs going on now) behind one confirmation; while it is on, the
 * banner and 재개. A phone that sees only some workspaces may stop everything but not release it (the computer says so).
 */
export function PauseAllCard({ hostId, hostName, paused }: { hostId: string; hostName: string; paused: boolean }) {
  const styles = useStyles(makeStyles);
  const client = useBotsClient(hostId);
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);

  const run = (stop: boolean | null) => {
    if (!client || busy) return;
    setBusy(true);
    (stop === null ? client.botResume() : client.botPause(stop))
      .then(() => showToast(t(stop === null ? 'phone.bots.pause.resumed' : 'phone.bots.pause.done'), 'success'))
      .catch((error: unknown) => showToast(describeError(error), 'error'))
      .finally(() => {
        setBusy(false);
        setConfirming(false);
        refreshBots(hostId);
      });
  };

  return (
    <View style={styles.card} testID="bots-pause-all">
      <View style={styles.cardHead}>
        <StatusDot tone={paused ? 'wait' : 'idle'} />
        <Text numberOfLines={2} style={styles.cardSubject}>
          {paused ? `${hostName} · ${t('automation.paused.banner')}` : hostName}
        </Text>
      </View>
      <View style={styles.actions}>
        {paused ? (
          <Button compact tone="primary" label={t('automation.paused.resume')} busy={busy} disabled={!client || busy} onPress={() => run(null)} />
        ) : (
          <Button compact tone="danger" label={t('automation.paused.pauseAndStop')} disabled={!client || busy} onPress={() => setConfirming(true)} />
        )}
      </View>
      <ConfirmDialog
        visible={confirming}
        title={t('phone.bots.pause.confirmTitle')}
        description={t('phone.bots.pause.confirmBody', { host: hostName })}
        confirmLabel={t('automation.paused.pauseAndStop')}
        destructive
        busy={busy}
        onConfirm={() => run(true)}
        onCancel={() => setConfirming(false)}
      />
    </View>
  );
}

/**
 * One trigger action waiting for the person (MC-99): the event's type and subject with its title, the rule and where, what will
 * run, when; 실행 asks once more (it starts work on the computer), 건너뛰기 does not. Decided only here in the app.
 */
export function ApprovalCard({ hostId, hostName, approval }: { hostId: string; hostName: string; approval: MobileBotApproval }) {
  const styles = useStyles(makeStyles);
  const client = useBotsClient(hostId);
  const drop = useBotsStore((store) => store.dropApproval);
  const connection = useBotsStore((store) => store.hosts[hostId]?.connection);
  const stillConnected = () => useBotsStore.getState().hosts[hostId]?.connection === connection;
  const [busy, setBusy] = useState<'approve' | 'skip' | null>(null);
  const [confirming, setConfirming] = useState(false);
  const now = useNow(60_000);

  // The host may withdraw the row (or another device may answer) with a
  // confirmation still open. The same guard also closes the gap before re-render.
  const active = useRef(false);
  const answering = useRef(false);
  useLayoutEffect(() => {
    active.current = true;
    return () => { active.current = false; };
  }, []);
  const decide = (verb: 'approve' | 'skip') => {
    if (!active.current || !client || !stillConnected() || answering.current || busy) return;
    answering.current = true;
    setBusy(verb);
    client
      .botApproval(approval.id, verb)
      .then((answer) => {
        if (!stillConnected()) return;
        drop(hostId, approval.id);
        showToast(
          answer.note ?? t(verb === 'approve' ? 'phone.bots.approvals.ran' : 'phone.bots.approvals.skipped'),
          'success',
        );
      })
      .catch((error: unknown) => {
        if (!stillConnected()) return;
        showToast(describeError(error), 'error');
        refreshBots(hostId);
      })
      .finally(() => {
        answering.current = false;
        setBusy(null);
        setConfirming(false);
      });
  };

  const link = openableLink(approval.url);
  return (
    <View style={styles.card} testID="bot-approval">
      <View style={styles.cardHead}>
        <StatusDot tone="wait" />
        <Text numberOfLines={1} style={styles.cardType}>
          {approval.type || '—'}
        </Text>
        <Text numberOfLines={1} style={styles.cardSubject}>
          {approval.subject}
        </Text>
      </View>
      {approval.title ? (
        <Text
          numberOfLines={2}
          style={[styles.cardTitle, link && styles.link]}
          onPress={link ? () => void Linking.openURL(link) : undefined}
        >
          {approval.title}
        </Text>
      ) : null}
      <View style={styles.lines}>
        <Text style={styles.lineLabel}>{t('automation.approvals.rule')}</Text>
        <Text style={styles.lineValue}>{[approval.rule, approval.workspace].filter(Boolean).join(' · ')}</Text>
        <Text style={styles.lineLabel}>{t('automation.approvals.what')}</Text>
        <Text style={styles.lineValue}>{approval.what}</Text>
        {approval.preview && <>
          <Text style={styles.lineLabel}>{t('automation.preview.title')}</Text>
          <Text style={styles.lineValue}>{approval.preview}</Text>
        </>}
        <Text style={styles.lineLabel}>{t('automation.approvals.when')}</Text>
        <Text style={styles.lineValue}>{ageText(approval.at, now) ?? approval.at}</Text>
      </View>
      <View style={styles.actions}>
        <Button
          compact
          tone="primary"
          label={t('automation.approvals.run')}
          busy={busy === 'approve'}
          disabled={!client || busy !== null}
          onPress={() => setConfirming(true)}
        />
        <Button
          compact
          label={t('automation.approvals.skip')}
          busy={busy === 'skip'}
          disabled={!client || busy !== null}
          onPress={() => decide('skip')}
        />
      </View>
      <ConfirmDialog
        visible={confirming}
        title={t('phone.bots.approvals.confirmTitle', { rule: approval.rule })}
        description={t('phone.bots.approvals.confirmBody', { what: approval.what, host: hostName })}
        confirmLabel={t('automation.approvals.run')}
        busy={busy === 'approve'}
        onConfirm={() => decide('approve')}
        onCancel={() => setConfirming(false)}
      />
    </View>
  );
}

/**
 * One report in 봇 알림: the status dot and word, @name (left out on a bot's own screen), the summary and when, an unread dot. Opening
 * it marks it read and shows its links, what fired it, 다시 실행 and 창 열기.
 */
export function ReportRow({
  hostId,
  report,
  first,
  last,
  showHandle = true,
}: {
  hostId: string;
  report: MobileBotReport;
  first: boolean;
  last: boolean;
  showHandle?: boolean;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const client = useBotsClient(hostId);
  const markRead = useBotsStore((store) => store.read);
  const bots = useShownBots(hostId)?.data?.bots;
  const hostName = useHostName(hostId);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const now = useNow(60_000);
  const tone = reportTone(report.status);
  const word = t(REPORT_STATUS_KEYS[report.status]);
  const age = ageText(report.at, now);
  // MC-443: when it was last checked (a result counted again moves it), its links named by what they are, and where the rest is.
  const activity = activityOf(report);
  const checked = activity !== undefined ? t('phone.bots.report.checkedAt', { time: clockWords(activity, now, t, language()) }) : undefined;
  const fresh = resultKind(report) === 'new' && report.status !== 'ok';
  const parts = reportParts(report);
  const place = reportPlace(report, bots ?? []);
  const where = { host: hostName, handle: report.handle };

  const read = () => {
    if (!report.read && client) {
      markRead(hostId, report.id);
      client.botReport(report.id, 'read').catch(() => refreshBots(hostId));
    }
  };

  const toggle = () => {
    const opening = !open;
    setOpen(opening);
    if (opening) read();
  };

  // Opening its source reads it too.
  const visit = (url: string) => {
    read();
    void Linking.openURL(url);
  };

  // MC-441: 다시 실행 asks first, as the desktop's does: what it starts, where, and what changed or blocks it; it runs only on a yes,
  // never while something blocks it.
  const capabilities = useCapabilities(hostId, client);
  const [ask, setAsk] = useState<RerunAsk | null>(null);
  // The version of the job the preview showed: the yes sends it back, so the desktop refuses a job changed while this was open.
  const [shown, setShown] = useState<string | undefined>(undefined);
  const rerun = () => {
    if (!client || busy) return;
    if (!hasCapability(capabilities, 'rerunPreview')) {
      setShown(undefined);
      setAsk(rerunAsk(undefined, report, t));
      return;
    }
    setBusy(true);
    client
      .botReport(report.id, 'rerun-preview')
      .then((answer) => {
        const preview = parseRerunPreview(answer.preview);
        setShown(preview?.version);
        const next = rerunAsk(preview ?? { name: '', what: '', same: false, changes: [], blocked: [], error: t('automation.retry.gone') }, report, t);
        if (next.error) showToast(next.error, 'error');
        else setAsk(next);
      })
      .catch((error: unknown) => showToast(describeError(error), 'error'))
      .finally(() => setBusy(false));
  };
  const rerunConfirmed = () => {
    if (!client) return;
    setBusy(true);
    client
      .botReport(report.id, 'rerun', undefined, shown)
      .then(() => showToast(t('bot.report.rerunStarted', { handle: report.handle }), 'success'))
      .catch((error: unknown) => showToast(describeError(error), 'error'))
      .finally(() => {
        setBusy(false);
        setAsk(null);
      });
  };

  const event = openableLink(parts.eventUrl);
  return (
    <View style={[styles.row, styles.reportRow, first && styles.first, last && styles.last]}>
      {first ? null : <View style={styles.rule} />}
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        accessibilityLabel={t('phone.bots.reportLabel', {
          handle: report.handle,
          status: word,
          summary: report.summary,
        })}
        onPress={toggle}
        style={({ pressed }) => [styles.reportHead, pressed && styles.pressedSoft]}
      >
        <View style={styles.dotWrap}>
          <StatusDot tone={tone} />
        </View>
        <View style={styles.body}>
          <View style={styles.headLine}>
            {showHandle ? (
              <Text numberOfLines={1} style={styles.handle}>
                @{report.handle}
              </Text>
            ) : null}
            <Text style={[styles.stateWord, { color: toneColors(palette, tone).ink }]}>{word}</Text>
            {fresh ? (
              <View style={styles.tag}>
                <Text numberOfLines={1} style={styles.tagText}>
                  {t('phone.bots.report.new')}
                </Text>
              </View>
            ) : null}
            <View style={styles.spacer} />
            {report.unread ? <UnreadDot label={t('bot.report.unread')} /> : null}
            {age ? <Text style={styles.age}>{age}</Text> : null}
          </View>
          {report.summary ? (
            <Text numberOfLines={open ? undefined : 2} style={[styles.summary, report.unread && styles.reportTextUnread]}>
              {report.summary}
            </Text>
          ) : null}
          {checked ? <Text style={styles.line}>{checked}</Text> : null}
          {report.repeat > 1 ? <Text style={styles.line}>{t('bot.report.repeat', { count: report.repeat })}</Text> : null}
        </View>
      </Pressable>
      {/* MC-443: the source opens at once, even folded: its first link (all of them once opened); none, no button. */}
      {!open && parts.links.length > 0 ? (
        <View style={[styles.actions, styles.foldedLinks]}>
          <Button
            compact
            label={t('phone.bots.report.view', { name: parts.links[0]!.name })}
            onPress={() => visit(parts.links[0]!.url)}
          />
        </View>
      ) : null}
      {open ? (
        <View style={styles.reportBody}>
          {parts.links.length > 0 ? (
            <View style={styles.actions}>
              {parts.links.map((link) => (
                <Button
                  key={link.url}
                  compact
                  label={t('phone.bots.report.view', { name: link.name })}
                  accessibilityHint={link.url}
                  onPress={() => visit(link.url)}
                />
              ))}
            </View>
          ) : null}
          {parts.lines.map((line, index) => (
            <View key={`${index}:${line.text}`}>
              <Text style={styles.item}>• {line.text}</Text>
              {line.onComputer ? <Text style={styles.line}>{t('phone.bots.report.onComputer', where)}</Text> : null}
            </View>
          ))}
          {report.job || report.reason ? (
            <Text style={styles.line}>
              {[report.job, report.reason ? t('bot.report.trigger', { reason: report.reason }) : undefined]
                .filter(Boolean)
                .join(' · ')}
            </Text>
          ) : null}
          {/* MC-443: the full answer and its result files stay in the bot's window on the computer (opened through the pane's own
              result links, MC-427/428); a window since closed is said, never replaced by another. */}
          {place === 'open' ? <Text style={styles.line}>{t('phone.bots.report.where', where)}</Text> : null}
          {place === 'gone' ? <Text style={styles.line}>{t('phone.bots.report.gone', where)}</Text> : null}
          <View style={styles.actions}>
            {report.rerun ? (
              <Button compact label={t('bot.report.rerun')} busy={busy} disabled={!client || busy} onPress={rerun} />
            ) : null}
            {place === 'open' && report.pane ? (
              <Button compact label={t('bot.report.open')} onPress={() => openBotPane(hostId, report.pane!)} />
            ) : null}
            {event ? <Button compact label={t('bot.report.event')} onPress={() => visit(event)} /> : null}
          </View>
          {/* MC-441: something blocks it: said, and nothing to press but 취소. */}
          {ask && !ask.confirmLabel ? (
            <View>
              <Text style={styles.line}>{ask.description}</Text>
              <View style={styles.actions}>
                <Button compact label={t('common.cancel')} onPress={() => setAsk(null)} />
              </View>
            </View>
          ) : null}
        </View>
      ) : null}
      <ConfirmDialog
        visible={!!ask?.confirmLabel}
        title={ask?.title ?? ''}
        description={ask?.description ?? ''}
        confirmLabel={ask?.confirmLabel ?? ''}
        busy={busy}
        onConfirm={rerunConfirmed}
        onCancel={() => setAsk(null)}
      />
    </View>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    row: {
      alignItems: 'flex-start',
      backgroundColor: palette.surface,
      flexDirection: 'row',
      gap: spacing.lg,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
    },
    reportRow: { flexDirection: 'column', gap: 0, paddingHorizontal: 0, paddingVertical: 0 },
    reportHead: {
      alignItems: 'flex-start',
      flexDirection: 'row',
      gap: spacing.lg,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
    },
    reportBody: { gap: spacing.sm, paddingBottom: spacing.lg, paddingLeft: spacing.lg + 14 + spacing.lg, paddingRight: spacing.lg },
    foldedLinks: { marginTop: 0, paddingBottom: spacing.md, paddingLeft: spacing.lg + 14 + spacing.lg, paddingRight: spacing.lg },
    received: { color: palette.textMuted, fontSize: 12.5, lineHeight: 17 },
    first: { borderTopLeftRadius: LIST_RADIUS, borderTopRightRadius: LIST_RADIUS },
    last: { borderBottomLeftRadius: LIST_RADIUS, borderBottomRightRadius: LIST_RADIUS },
    pressed: { backgroundColor: palette.surfaceRaised },
    pressedSoft: { opacity: 0.75 },
    rule: {
      backgroundColor: palette.border,
      height: 1,
      left: spacing.lg + 14 + spacing.lg,
      position: 'absolute',
      right: 0,
      top: 0,
    },
    dotWrap: { paddingTop: spacing.xs },
    body: { flex: 1, gap: 1, minWidth: 0 },
    headLine: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    spacer: { flex: 1 },
    handle: { color: palette.text, flexShrink: 1, fontSize: 15, fontWeight: '700', lineHeight: 20 },
    tag: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.round,
      borderWidth: StyleSheet.hairlineWidth,
      flexShrink: 1,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.xs / 2,
    },
    tagText: { color: palette.textMuted, fontSize: 11.5, fontWeight: '600' },
    stateWord: { fontSize: 12.5, fontWeight: '700' },
    line: { color: palette.textMuted, fontSize: 12.5, lineHeight: 17 },
    reportLine: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    reportText: { color: palette.textMuted, flex: 1, fontSize: 12.5, lineHeight: 17 },
    reportTextUnread: { color: palette.text, fontWeight: '600' },
    unread: { backgroundColor: palette.accent, borderRadius: radius.round, height: 7, width: 7 },
    age: { color: palette.textFaint, fontSize: 12 },
    summary: { color: palette.textMuted, fontSize: 13.5, lineHeight: 19 },
    item: { color: palette.text, fontSize: 13.5, lineHeight: 19 },
    link: { color: palette.accent, textDecorationLine: 'underline' },
    actions: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.md, marginTop: spacing.sm },
    card: {
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: LIST_RADIUS,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.md,
      padding: spacing.xl,
    },
    cardHead: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    cardType: { color: palette.text, fontSize: 13.5, fontWeight: '700' },
    cardSubject: { color: palette.textMuted, flex: 1, fontSize: 13 },
    cardTitle: { color: palette.text, fontSize: 14.5, fontWeight: '600', lineHeight: 20 },
    lines: { gap: 1 },
    lineLabel: { color: palette.textFaint, fontSize: 11.5, fontWeight: '700', marginTop: spacing.sm },
    lineValue: { color: palette.text, fontSize: 13.5, lineHeight: 19 },
  });

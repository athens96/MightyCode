import { useCallback, useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import type { GlanceUsage, MobilePermission, MobileSessionDetail, QuestionAnswers } from '@/api/types';
import { Icon } from '@/components/icons';
import { PermissionCard } from '@/components/permission-card';
import { ProviderMark } from '@/components/provider-mark';
import { QuestionnaireCard } from '@/components/questionnaire-card';
import { BottomSheet, ConfirmDialog, DialogButton } from '@/components/sheets';
import { Card } from '@/components/ui';
import { antigravityActions } from '@/lib/antigravity-permission';
import { hostQuotas, quotaAge, type GlanceHost, type GlanceSummary, type GlanceTask } from '@/lib/glance/model';
import { language, t } from '@/lib/i18n';
import { modelLabel } from '@/lib/model-label';
import { useHostClient } from '@/store/live';
import { showToast } from '@/store/toast';
import { providerLabel, radius, spacing, typeScale, usePalette, useStyles, type Palette } from '@/theme';

/**
 * MC-475: the "지금" screen the home widget opens, top to bottom: the computers, what needs an answer, the remaining
 * limits, what is running and, folded at the bottom, today's usage. A task opens in a sheet that answers it in place.
 */

function time(at: number): string {
  return new Date(at).toLocaleTimeString(language(), { hour: '2-digit', minute: '2-digit' });
}

function dateTime(at: number): string {
  return new Date(at).toLocaleString(language(), { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });
}

function number(value: number): string {
  return value.toLocaleString(language(), { maximumFractionDigits: 1 });
}

/** How long until a moment, in the two largest units: "38분", "1시간 23분", "2일 18시간". */
export function duration(ms: number): string {
  const minutes = Math.max(1, Math.ceil(ms / 60_000));
  if (minutes < 60) return t('glanceMobile.minutes', { count: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t('glanceMobile.hoursMinutes', { hours, minutes: minutes % 60 });
  return t('glanceMobile.daysHours', { days: Math.floor(hours / 24), hours: hours % 24 });
}

/** Remaining share of a limit; the widget and this screen use the same bands. */
export function remainingTone(remaining: number): 'low' | 'warn' | 'ok' {
  return remaining < 10 ? 'low' : remaining < 30 ? 'warn' : 'ok';
}

const kindKey = (kind: GlanceTask['kind']) =>
  kind === 'loop' ? 'glanceMobile.loop' : kind === 'bot' ? 'glanceMobile.bot' : 'glanceMobile.session';

/** What a waiting pane asks, as the desktop marks it (MC-26); bots and loops carry no text. */
export function attentionOf(task: GlanceTask, hosts: GlanceHost[]): { text?: string; preview?: string } {
  if (task.kind !== 'session') return {};
  const session = hosts.find((h) => h.id === task.hostId)?.state?.sessions.find((s) => s.id === task.id);
  return { text: session?.attention?.text, preview: session?.preview?.text };
}

export function HostStrip({ summary, onOpen }: { summary: GlanceSummary; onOpen(host: GlanceHost): void }) {
  const styles = useStyles(makeStyles);
  const palette = usePalette();
  return (
    <View style={styles.strip}>
      {summary.hosts.map((host) => {
        const online = !!host.state;
        const count = summary.tasks.filter((task) => task.hostId === host.id).length;
        const caption = host.revoked ? t('phone.hosts.reachability.unauthorized') : online
          ? (count ? t('glanceMobile.hostTasks', { count }) : t('glanceMobile.hostIdle'))
          : host.checkedAt ? t('glanceMobile.hostOffline', { time: dateTime(host.checkedAt) }) : t('glanceMobile.hostNoAnswer');
        return (
          <Pressable
            key={host.id}
            accessibilityRole="button"
            onPress={() => onOpen(host)}
            style={({ pressed }) => [styles.hostCard, !online && styles.hostOff, pressed && styles.pressed]}
          >
            <View style={styles.inline}>
              <View style={[styles.dot, online ? { backgroundColor: palette.success } : styles.dotOff]} />
              <Text numberOfLines={1} style={styles.title}>{host.revoked ? t('glanceMobile.unknown') : host.name}</Text>
            </View>
            <Text numberOfLines={1} style={styles.caption}>{caption}</Text>
          </Pressable>
        );
      })}
    </View>
  );
}

export function SectionTitle({ title, note }: { title: string; note?: string }) {
  const styles = useStyles(makeStyles);
  return (
    <View style={styles.section}>
      <Text accessibilityRole="header" style={styles.heading}>{title}</Text>
      {note ? <Text style={styles.caption}>{note}</Text> : null}
    </View>
  );
}

export function WaitingCard({ task, hosts, onAnswer, onOpen }: {
  task: GlanceTask; hosts: GlanceHost[]; onAnswer(task: GlanceTask): void; onOpen(task: GlanceTask): void;
}) {
  const styles = useStyles(makeStyles);
  const palette = usePalette();
  const { text, preview } = attentionOf(task, hosts);
  const ask = text || preview;
  return (
    <View style={[styles.card, styles.waitCard]}>
      <View style={styles.inline}>
        <View style={[styles.dot, { backgroundColor: palette.wait }]} />
        <Text numberOfLines={2} style={[styles.title, styles.grow]}>{task.title || t(kindKey(task.kind))}</Text>
      </View>
      <Text style={[styles.caption, styles.indent]}>{task.hostName} · {t(kindKey(task.kind))}</Text>
      {ask ? <Text numberOfLines={4} style={styles.bubble}>{ask}</Text> : null}
      <View style={styles.buttons}>
        <Pressable
          accessibilityRole="button"
          onPress={() => onAnswer(task)}
          style={({ pressed }) => [styles.primary, { backgroundColor: palette.wait }, pressed && styles.pressed]}
        >
          <Text style={[styles.primaryText, { color: palette.onWait }]}>{t('glanceMobile.answer')}</Text>
        </Pressable>
        <Pressable
          accessibilityRole="button"
          onPress={() => onOpen(task)}
          style={({ pressed }) => [styles.secondary, pressed && styles.pressed]}
        >
          <Text style={styles.secondaryText}>{t(task.kind === 'session' ? 'glanceMobile.openTask' : 'glanceMobile.open')}</Text>
        </Pressable>
      </View>
    </View>
  );
}

export function RunningList({ tasks, onSelect }: { tasks: GlanceTask[]; onSelect(task: GlanceTask): void }) {
  const styles = useStyles(makeStyles);
  const palette = usePalette();
  return (
    <View style={styles.listCard}>
      {tasks.map((task, index) => (
        <Pressable
          key={JSON.stringify([task.hostId, task.kind, task.id])}
          accessibilityRole="button"
          accessibilityHint={t('glanceMobile.openHint')}
          onPress={() => onSelect(task)}
          style={({ pressed }) => [styles.row, index > 0 && styles.rowLine, pressed && styles.pressed]}
        >
          <View style={[styles.dot, {
            backgroundColor: task.kind === 'loop' ? palette.blockTask : task.kind === 'bot' ? palette.success : palette.run,
          }]} />
          <View style={styles.grow}>
            <Text numberOfLines={1} style={styles.title}>{task.title || t(kindKey(task.kind))}</Text>
            <Text numberOfLines={1} style={styles.caption}>{task.hostName} · {t(kindKey(task.kind))}</Text>
          </View>
          <Icon name="chevronRight" color={palette.textFaint} size={17} />
        </Pressable>
      ))}
    </View>
  );
}

function QuotaRow({ quota, now, source }: { quota: GlanceUsage['quotas'][number]; now: number; source?: string }) {
  const styles = useStyles(makeStyles);
  const palette = usePalette();
  const { usedPercent, period, measuredAt, resetsAt } = quota;
  const age = quotaAge(quota, now);
  const remaining = Math.max(0, Math.round(100 - usedPercent));
  const tone = remainingTone(remaining);
  const color = age === 'stale' ? palette.textFaint : tone === 'low' ? palette.danger : tone === 'warn' ? palette.warning : palette.accent;
  const window = period === '5h' ? t('glanceMobile.fiveHours') : period === '7d' ? t('glanceMobile.week') : period;
  return (
    <View accessible style={styles.quota}>
      <View style={styles.line}>
        <Text style={styles.label}>{t('glanceMobile.windowLeft', { window })}{source ? ` · ${source}` : ''}</Text>
        {age === 'expired' ? null : <Text style={[styles.percent, { color }]}>{remaining}%</Text>}
      </View>
      {age === 'expired' ? <Text style={styles.caption}>{t('glanceMobile.expired')}</Text> : (
        <>
          <View style={styles.track}>
            <View style={[styles.fill, { backgroundColor: color, width: `${remaining}%` }]} />
          </View>
          {resetsAt !== undefined && (
            <Text style={[styles.caption, tone === 'low' && age === 'fresh' && { color: palette.danger, fontWeight: '700' }]}>
              {t('glanceMobile.resetsIn', { left: duration(resetsAt - now), time: dateTime(resetsAt) })}
            </Text>
          )}
          {age === 'stale' && <Text style={styles.waiting}>{t('glanceMobile.stale', { time: dateTime(measuredAt) })}</Text>}
        </>
      )}
    </View>
  );
}

/** One card per provider account a computer reports; computers are never merged (there is no shared account id). */
export function LimitsSection({ summary, now, onHelp }: { summary: GlanceSummary; now: number; onHelp(): void }) {
  const styles = useStyles(makeStyles);
  const online = summary.hosts.filter((host) => host.state);
  const groups = new Map<string, { title: string; host: GlanceHost; quotas: GlanceUsage['quotas'] }>();
  for (const host of online) {
    for (const quota of hostQuotas(host.usage)) {
      const name = quota.group.toLowerCase() === quota.provider.toLowerCase()
        ? providerLabel(quota.provider) : `${providerLabel(quota.provider)} · ${quota.group}`;
      const key = JSON.stringify([host.id, name]);
      const group = groups.get(key) ?? { title: name, host, quotas: [] };
      group.quotas.push(quota);
      groups.set(key, group);
    }
  }
  if (groups.size) {
    const several = online.length > 1;
    return (
      <>
        {[...groups.entries()].map(([key, group]) => (
          <View key={key} style={styles.card}>
            <View style={styles.line}>
              <Text style={styles.heading}>{group.title}</Text>
              {several ? <Text style={styles.caption}>{group.host.name}</Text> : null}
            </View>
            {group.quotas
              .sort((a, b) => Number(b.period === '5h') - Number(a.period === '5h'))
              .map((quota, index) => <QuotaRow key={index} quota={quota} now={now} />)}
          </View>
        ))}
      </>
    );
  }
  const off = online.some((host) => host.usage?.quotaState === 'private');
  if (off) {
    return (
      <View style={[styles.card, styles.dashed]}>
        <Text style={styles.heading}>{t('glanceMobile.limitsOff')}</Text>
        <Text style={styles.body}>{t('glanceMobile.limitsOffHint')}</Text>
        <View style={styles.buttons}>
          <Pressable accessibilityRole="button" onPress={onHelp} style={({ pressed }) => [styles.blue, pressed && styles.pressed]}>
            <Text style={styles.blueText}>{t('glanceMobile.limitsHow')}</Text>
          </Pressable>
        </View>
      </View>
    );
  }
  const unsupported = online.length > 0 && online.every((host) => host.unsupported);
  return (
    <View style={styles.card}>
      <Text style={styles.caption}>
        {t(!online.length ? 'glanceMobile.offline' : unsupported ? 'glanceMobile.unsupported' : 'glanceMobile.unavailable')}
      </Text>
    </View>
  );
}

function ModelRows({ models }: { models: GlanceUsage['models'] }) {
  const styles = useStyles(makeStyles);
  if (!models.length) return <Text style={styles.caption}>{t('glanceMobile.noneToday')}</Text>;
  return models.map(({ model, provider, tokens }, index) => (
    <View accessible key={index} style={styles.line}>
      <View style={styles.identity}>
        <ProviderMark provider={provider} size={17} />
        <View style={styles.grow}>
          <Text style={styles.title}>{modelLabel(model)}</Text>
          <Text style={styles.caption}>{providerLabel(provider)}</Text>
        </View>
      </View>
      <Text style={styles.amount}>{t('glanceMobile.tokens', { count: number(tokens) })}</Text>
    </View>
  ));
}

/** Today's usage, folded: the cost is a detail now, not the headline (MC-475). MC-492: opened from outside when held (`open`). */
export function UsageFooter({ summary, open: held, onToggle }: { summary: GlanceSummary; open?: boolean; onToggle?: (open: boolean) => void }) {
  const styles = useStyles(makeStyles);
  const palette = usePalette();
  const [own, setOwn] = useState(false);
  const open = held ?? own;
  const setOpen = onToggle ?? setOwn;
  const counts = summary.counts;
  if (!counts) return null;
  const amount = counts.cost !== null ? `$${counts.cost.toFixed(2)}` : t('glanceMobile.tokens', { count: number(counts.tokens) });
  return (
    <View style={styles.footer}>
      <Pressable accessibilityRole="button" onPress={() => setOpen(!open)} style={({ pressed }) => [styles.footerLine, pressed && styles.pressed]}>
        <Text style={styles.caption}>{t('glanceMobile.usageToday')} {amount}</Text>
        <Text style={[styles.caption, { color: palette.accent, fontWeight: '700' }]}>
          {t(open ? 'glanceMobile.usageLess' : 'glanceMobile.usageMore')}
        </Text>
      </Pressable>
      {open ? (
        <View style={styles.card}>
          <Text accessibilityRole="header" style={styles.heading}>{t('glanceMobile.byModel')}</Text>
          <ModelRows models={counts.models} />
          <Text style={styles.caption}>{t('glanceMobile.usageHint')}</Text>
        </View>
      ) : null}
    </View>
  );
}

export function LimitsHelpSheet({ visible, onClose, onRecheck }: { visible: boolean; onClose(): void; onRecheck(): void }) {
  const styles = useStyles(makeStyles);
  return (
    <BottomSheet
      visible={visible}
      onClose={onClose}
      title={t('glanceMobile.limitsHelpTitle')}
      note={t('glanceMobile.limitsHelpBody')}
      footer={
        <>
          <DialogButton label={t('dialog.close')} onPress={onClose} />
          <DialogButton label={t('glanceMobile.limitsRecheck')} kind="primary" onPress={() => { onRecheck(); onClose(); }} />
        </>
      }
    >
      {(['glanceMobile.limitsStep1', 'glanceMobile.limitsStep2', 'glanceMobile.limitsStep3'] as const).map((key, index) => (
        <View key={key} style={styles.step}>
          <View style={styles.stepNumber}><Text style={styles.stepText}>{index + 1}</Text></View>
          <Text style={[styles.body, styles.grow]}>{t(key)}</Text>
        </View>
      ))}
    </BottomSheet>
  );
}

type Loaded = { detail?: MobileSessionDetail; failed?: boolean };

/** What the sheet can answer in place: a plain approval or a questionnaire. Plans, Antigravity cards and terminal prompts open the chat. */
function inPlace(detail: MobileSessionDetail | undefined) {
  const permissions = detail?.permissions ?? [];
  const question = permissions.find((p) => p.questionnaire);
  const approval = permissions.find((p) => !p.questionnaire && !p.plan && !antigravityActions(p));
  const elsewhere = !!detail?.terminalPrompt || permissions.some((p) => p.plan || (!p.questionnaire && antigravityActions(p)));
  return { question, approval, elsewhere };
}

/**
 * A task without leaving the screen: what it asks or does, its answer in place, a reply, a stop. Everything is read fresh
 * from the computer when the sheet opens; the summary's state only says which task it is.
 */
export function TaskSheet({ task, hosts, focusReply, onClose, onOpen, onChanged }: {
  task: GlanceTask | undefined; hosts: GlanceHost[]; focusReply: boolean;
  onClose(): void; onOpen(task: GlanceTask): void; onChanged(): void;
}) {
  const styles = useStyles(makeStyles);
  const palette = usePalette();
  const client = useHostClient(task?.hostId);
  const [loaded, setLoaded] = useState<Loaded>({});
  const [reply, setReply] = useState('');
  const [busy, setBusy] = useState(false);
  const [confirmStop, setConfirmStop] = useState(false);
  const session = task?.kind === 'session' ? task.id : undefined;

  useEffect(() => {
    setLoaded({});
    setReply('');
    if (!client || !session) return;
    const controller = new AbortController();
    client.session(session, { wait: 0, signal: controller.signal })
      .then((detail) => { if (!controller.signal.aborted) setLoaded({ detail }); })
      .catch(() => { if (!controller.signal.aborted) setLoaded({ failed: true }); });
    return () => controller.abort();
  }, [client, session]);

  const act = useCallback(async (run: () => Promise<unknown>, done: string) => {
    setBusy(true);
    try {
      await run();
      showToast(t(done), 'success');
      onChanged();
      onClose();
    } catch {
      showToast(t('glanceMobile.answerFailed'), 'error');
    } finally {
      setBusy(false);
    }
  }, [onChanged, onClose]);

  if (!task) return null;
  const { text, preview } = attentionOf(task, hosts);
  const { question, approval, elsewhere } = inPlace(loaded.detail);
  const decide = (permission: MobilePermission, allow: boolean) => client && act(
    () => client.respondPermission(session!, { requestId: permission.id, runId: permission.runId, allow }), 'glanceMobile.sent');
  const answer = (permission: MobilePermission, answers: QuestionAnswers) => client && act(
    () => client.answer(session!, { requestId: permission.id, runId: permission.runId, answers }), 'glanceMobile.sent');
  const send = () => client && reply.trim() && act(
    () => client.submit(session!, reply.trim(), task.waiting ? {} : { mode: 'queue' }), 'glanceMobile.sent');
  const loading = !!session && !loaded.detail && !loaded.failed;
  return (
    <>
      <BottomSheet
        visible={!confirmStop}
        onClose={onClose}
        title={task.title || t(kindKey(task.kind))}
        note={`${task.hostName} · ${t(kindKey(task.kind))} · ${task.waiting ? t('glanceMobile.attention') : t('glanceMobile.running')}`}
        footerStart={session && !task.waiting
          ? <DialogButton label={t('glanceMobile.stop')} kind="danger" disabled={busy} onPress={() => setConfirmStop(true)} />
          : undefined}
        footer={<DialogButton label={t(session ? 'glanceMobile.openTask' : 'glanceMobile.open')} kind="primary" onPress={() => onOpen(task)} />}
      >
        {text || preview ? <Text style={styles.bubble}>{text || preview}</Text> : null}
        {loading ? <Text style={styles.caption}>{t('glanceMobile.loadingTask')}</Text> : null}
        {question?.questionnaire ? (
          <QuestionnaireCard
            hostId={task.hostId}
            sessionId={task.id}
            permission={question}
            questionnaire={question.questionnaire}
            busy={busy}
            waiting={1}
            maxBodyHeight={320}
            onCancel={() => void decide(question, false)}
            onAnswer={(answers) => void answer(question, answers)}
          />
        ) : approval ? (
          <PermissionCard permission={approval} busy={busy} onDecide={(allow) => void decide(approval, allow)} />
        ) : elsewhere ? (
          <Text style={styles.caption}>{t('glanceMobile.openInChat')}</Text>
        ) : session && loaded.detail && !loaded.detail.session.terminal ? (
          <View style={styles.replyBox}>
            <TextInput
              value={reply}
              onChangeText={setReply}
              autoFocus={focusReply}
              multiline
              editable={!busy}
              placeholder={t('glanceMobile.reply')}
              placeholderTextColor={palette.textFaint}
              style={styles.input}
            />
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={t('glanceMobile.send')}
              disabled={busy || !reply.trim()}
              onPress={() => void send()}
              style={({ pressed }) => [styles.send, (!reply.trim() || busy) && styles.disabled, pressed && styles.pressed]}
            >
              <Icon name="send" color={palette.onAccent} size={18} />
            </Pressable>
          </View>
        ) : null}
        {loaded.failed ? <Text style={styles.waiting}>{t('glanceMobile.missing')}</Text> : null}
      </BottomSheet>
      <ConfirmDialog
        visible={confirmStop}
        title={t('glanceMobile.stopConfirm')}
        description={task.title || t(kindKey(task.kind))}
        confirmLabel={t('glanceMobile.stop')}
        destructive
        busy={busy}
        onCancel={() => setConfirmStop(false)}
        onConfirm={() => {
          setConfirmStop(false);
          if (client && session) void act(() => client.stop(session), 'glanceMobile.stopped');
        }}
      />
    </>
  );
}

const makeStyles = (palette: Palette) => StyleSheet.create({
  strip: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.lg },
  hostCard: {
    flexGrow: 1, flexBasis: 140, gap: spacing.sm, backgroundColor: palette.surface, borderRadius: radius.lg,
    borderWidth: StyleSheet.hairlineWidth, borderColor: palette.border, paddingVertical: spacing.lg, paddingHorizontal: spacing.xl,
  },
  hostOff: { backgroundColor: palette.background },
  inline: { flexDirection: 'row', alignItems: 'center', gap: spacing.lg },
  dot: { width: 8, height: 8, borderRadius: 4 },
  dotOff: { borderWidth: 1.5, borderColor: palette.textFaint },
  section: { flexDirection: 'row', alignItems: 'baseline', justifyContent: 'space-between', marginTop: spacing.lg, paddingHorizontal: spacing.sm },
  heading: { ...typeScale.heading, color: palette.text, flexShrink: 1 },
  title: { ...typeScale.body, fontWeight: '700', color: palette.text, flexShrink: 1 },
  body: { ...typeScale.body, color: palette.textMuted },
  label: { color: palette.text, fontWeight: '600', fontSize: 14, flexShrink: 1 },
  caption: { color: palette.textMuted, fontSize: 13, flexShrink: 1 },
  waiting: { color: palette.warning, fontSize: 13, fontWeight: '700' },
  indent: { marginLeft: spacing.xxl },
  grow: { flex: 1, gap: spacing.sm },
  card: {
    backgroundColor: palette.surface, borderRadius: radius.card, padding: spacing.xxl, gap: spacing.xl,
    borderWidth: StyleSheet.hairlineWidth, borderColor: palette.border,
  },
  waitCard: { backgroundColor: palette.waitSoft, borderColor: palette.wait, gap: spacing.md },
  dashed: { borderStyle: 'dashed', borderWidth: 1 },
  bubble: {
    ...typeScale.body, color: palette.text, backgroundColor: palette.surface, borderRadius: radius.lg,
    borderWidth: StyleSheet.hairlineWidth, borderColor: palette.border, padding: spacing.xl, marginTop: spacing.md,
  },
  buttons: { flexDirection: 'row', gap: spacing.lg, marginTop: spacing.md },
  primary: { flex: 1, height: 40, borderRadius: 20, alignItems: 'center', justifyContent: 'center' },
  primaryText: { fontSize: 14, fontWeight: '700' },
  secondary: {
    height: 40, borderRadius: 20, paddingHorizontal: spacing.xxl, alignItems: 'center', justifyContent: 'center',
    backgroundColor: palette.surface, borderWidth: StyleSheet.hairlineWidth, borderColor: palette.border,
  },
  secondaryText: { fontSize: 14, fontWeight: '700', color: palette.text },
  blue: { height: 38, borderRadius: 19, paddingHorizontal: spacing.xxl, alignItems: 'center', justifyContent: 'center', backgroundColor: palette.accent },
  blueText: { fontSize: 14, fontWeight: '700', color: palette.onAccent },
  listCard: {
    backgroundColor: palette.surface, borderRadius: radius.card, paddingHorizontal: spacing.xxl,
    borderWidth: StyleSheet.hairlineWidth, borderColor: palette.border,
  },
  row: { flexDirection: 'row', alignItems: 'center', gap: spacing.xl, paddingVertical: spacing.xl },
  rowLine: { borderTopWidth: StyleSheet.hairlineWidth, borderColor: palette.border },
  pressed: { opacity: 0.7 },
  disabled: { opacity: 0.4 },
  line: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: spacing.md },
  quota: { gap: spacing.md },
  percent: { ...typeScale.number, fontSize: 24, lineHeight: 28 },
  track: { backgroundColor: palette.track, height: 8, borderRadius: radius.round, overflow: 'hidden' },
  fill: { height: 8, borderRadius: radius.round },
  identity: { flexDirection: 'row', alignItems: 'center', gap: spacing.lg, minWidth: 120, flex: 1 },
  amount: { color: palette.text, fontWeight: '700', fontSize: 15, fontVariant: ['tabular-nums'] },
  footer: { gap: spacing.lg, marginTop: spacing.lg },
  footerLine: { flexDirection: 'row', justifyContent: 'center', gap: spacing.lg, paddingVertical: spacing.lg },
  step: { flexDirection: 'row', alignItems: 'center', gap: spacing.xl, paddingVertical: spacing.md },
  stepNumber: { width: 26, height: 26, borderRadius: 13, backgroundColor: palette.accentMuted, alignItems: 'center', justifyContent: 'center' },
  stepText: { color: palette.accent, fontWeight: '800', fontSize: 13 },
  replyBox: {
    flexDirection: 'row', alignItems: 'flex-end', gap: spacing.lg, borderWidth: StyleSheet.hairlineWidth, borderColor: palette.border,
    borderRadius: radius.lg, padding: spacing.md, marginTop: spacing.lg,
  },
  input: { flex: 1, minHeight: 40, maxHeight: 120, color: palette.text, fontSize: 15, paddingHorizontal: spacing.lg },
  send: { width: 40, height: 40, borderRadius: 20, backgroundColor: palette.accent, alignItems: 'center', justifyContent: 'center' },
});

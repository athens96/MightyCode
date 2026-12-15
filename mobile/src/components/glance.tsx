import { Pressable, StyleSheet, Text, View } from 'react-native';
import { Icon } from '@/components/icons';
import { ProviderMark } from '@/components/provider-mark';
import { Card } from '@/components/ui';
import type { GlanceUsage } from '@/api/types';
import { hostQuotas, quotaAge, type GlanceHost, type GlanceSummary, type GlanceTask } from '@/lib/glance/model';
import { language, t } from '@/lib/i18n';
import { modelLabel } from '@/lib/model-label';
import { providerLabel, radius, spacing, typeScale, useStyles, usePalette, type Palette } from '@/theme';

function time(at: number): string {
  return new Date(at).toLocaleTimeString(language(), { hour: '2-digit', minute: '2-digit' });
}

function dateTime(at: number): string {
  return new Date(at).toLocaleString(language(), { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });
}

function number(value: number): string {
  return value.toLocaleString(language(), { maximumFractionDigits: 1 });
}

export function GlanceHeader({ summary }: { summary: GlanceSummary }) {
  const styles = useStyles(makeStyles);
  const { tasks, needsAttention, connected, counts, hosts, updatedAt } = summary;
  return (
    <Card style={styles.card}>
      <View style={styles.line}>
        <Text style={styles.caption}>{t('glanceMobile.connected', { online: connected, total: hosts.length })}</Text>
        {updatedAt > 0 && <Text style={styles.caption}>{t('glanceMobile.checked', { time: time(updatedAt) })}</Text>}
      </View>
      <View style={styles.metrics}>
        <View accessible style={styles.metric}>
          <Text style={styles.label}>{t('glanceMobile.tasks')}</Text>
          <Text style={styles.figure}>{connected ? tasks.length : '—'}</Text>
          {connected ? (
            <View style={styles.labels}>
              <Text style={styles.running}>{t('glanceMobile.runningCount', { count: tasks.length - needsAttention })}</Text>
              <Text style={needsAttention ? styles.waiting : styles.caption}>
                {t('glanceMobile.attentionCount', { count: needsAttention })}
              </Text>
            </View>
          ) : <Text style={styles.caption}>{t('glanceMobile.unknown')}</Text>}
        </View>
        <View accessible style={styles.metric}>
          <Text style={styles.label}>{t('glanceMobile.today')}</Text>
          <Text style={styles.figure}>{counts ? number(counts.tokens) : '—'}</Text>
          <Text style={styles.caption}>
            {counts ? t('glanceMobile.models', { count: counts.models.length }) :
              t(connected ? 'glanceMobile.bySource' : 'glanceMobile.unknown')}
          </Text>
        </View>
      </View>
      {connected > 0 && connected < hosts.length && <Text style={styles.caption}>{t('glanceMobile.partial')}</Text>}
    </Card>
  );
}

export function TaskRow({ task, onSelect }: { task: GlanceTask; onSelect(task: GlanceTask): void }) {
  const styles = useStyles(makeStyles);
  const palette = usePalette();
  const mark = task.kind === 'bot' ? 'bots' : task.kind === 'loop' ? 'loops' : 'sessions';
  const tone = task.waiting ? palette.warning : palette.accent;
  const kind = t(task.kind === 'loop' ? 'glanceMobile.loop' : task.kind === 'bot' ? 'glanceMobile.bot' : 'glanceMobile.session');
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityHint={t('glanceMobile.openHint')}
      onPress={() => onSelect(task)}
      style={({ pressed }) => [styles.task, pressed && styles.pressed]}
    >
      <View style={[styles.icon, { backgroundColor: task.waiting ? palette.waitSoft : palette.accentMuted }]}>
        <Icon name={mark} color={tone} size={18} />
      </View>
      <View style={styles.grow}>
        <Text numberOfLines={2} style={styles.title}>{task.title || kind}</Text>
        <Text style={styles.caption}>{task.hostName} · {kind}</Text>
        <Text style={task.waiting ? styles.waiting : styles.running}>
          {t(task.waiting ? 'glanceMobile.attention' : 'glanceMobile.running')}
        </Text>
      </View>
      <Icon name="chevronRight" color={palette.textFaint} size={17} />
    </Pressable>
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

function QuotaRow({ quota, now }: { quota: GlanceUsage['quotas'][number]; now: number }) {
  const styles = useStyles(makeStyles);
  const palette = usePalette();
  const { usedPercent, period, measuredAt, resetsAt, provider, group } = quota;
  const age = quotaAge(quota, now);
  const label = providerLabel(provider);
  const window = period === '5h' ? t('glanceMobile.fiveHours') : period === '7d' ? t('glanceMobile.week') : period;
  return (
    <View accessible style={styles.group}>
      <View style={styles.line}>
        <Text style={styles.title}>{group.toLowerCase() === provider.toLowerCase() ? label : label + ' · ' + group}</Text>
        <Text style={styles.caption}>{window}</Text>
      </View>
      {age === 'expired' ? <Text style={styles.caption}>{t('glanceMobile.expired')}</Text> : (
        <>
          <View style={styles.track}>
            <View style={[styles.fill, {
              backgroundColor: usedPercent >= 80 ? palette.wait : palette.run,
              width: `${usedPercent}%`,
            }]} />
          </View>
          <View style={styles.line}>
            <Text style={styles.label}>{t('glanceMobile.used', { count: number(usedPercent) })}</Text>
            <Text style={styles.caption}>{t('glanceMobile.remaining', { count: number(100 - usedPercent) })}</Text>
          </View>
          {resetsAt !== undefined && <Text style={styles.caption}>{t('glanceMobile.resets', { time: dateTime(resetsAt) })}</Text>}
        </>
      )}
      <Text style={age === 'stale' ? styles.waiting : styles.caption}>
        {t(age === 'stale' ? 'glanceMobile.stale' : 'glanceMobile.measured', { time: dateTime(measuredAt) })}
      </Text>
    </View>
  );
}

function HostUsage({ host, now, breakdown }: { host: GlanceHost; now: number; breakdown: boolean }) {
  const styles = useStyles(makeStyles);
  const usage = host.usage;
  const quotas = hostQuotas(usage);
  return (
    <Card style={styles.card}>
      <View style={styles.line}>
        <Text accessibilityRole="header" style={styles.heading}>
          {host.revoked ? t('phone.hosts.reachability.unauthorized') : host.name}
        </Text>
        {host.checkedAt > 0 && <Text style={styles.caption}>{t('glanceMobile.checked', { time: time(host.checkedAt) })}</Text>}
      </View>
      {!host.state ? <Text style={styles.caption}>{t(host.revoked ? 'phone.hosts.repairDetail' : 'glanceMobile.offline')}</Text> :
        !usage ? <Text style={styles.caption}>{t(host.unsupported ? 'glanceMobile.unsupported' : 'glanceMobile.unknown')}</Text> :
        <>
          <Text style={styles.caption}>{usage.day} · {usage.timeZone} · {time(usage.measuredAt)}</Text>
          {breakdown && (usage.todayUntil <= now
            ? <Text style={styles.caption}>{t('glanceMobile.expired')}</Text>
            : <ModelRows models={usage.models} />)}
          <Text style={styles.label}>{t('glanceMobile.quotas')}</Text>
          {!quotas.length && <Text style={styles.caption}>
            {t(usage.quotaState === 'private' ? 'glanceMobile.private' : 'glanceMobile.unavailable')}
          </Text>}
          {quotas.map((quota, index) => <QuotaRow key={index} quota={quota} now={now} />)}
        </>}
    </Card>
  );
}

export function GlanceUsageDetail({ summary, now }: { summary: GlanceSummary; now: number }) {
  const styles = useStyles(makeStyles);
  return (
    <>
      {summary.counts && (
        <Card style={styles.card}>
          <Text accessibilityRole="header" style={styles.heading}>{t('glanceMobile.byModel')}</Text>
          <ModelRows models={summary.counts.models} />
        </Card>
      )}
      <Text style={styles.caption}>{t('glanceMobile.usageHint')}</Text>
      {summary.hosts.map((host) => <HostUsage key={host.id} host={host} now={now} breakdown={!summary.counts} />)}
    </>
  );
}

const makeStyles = (palette: Palette) => StyleSheet.create({
  card: { gap: spacing.xl },
  line: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: spacing.md },
  metrics: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.xl },
  metric: { flexBasis: 120, flexGrow: 1, maxWidth: '100%', gap: spacing.sm },
  heading: { ...typeScale.heading, color: palette.text, flexShrink: 1 },
  title: { ...typeScale.body, fontWeight: '700', color: palette.text, flexShrink: 1 },
  label: { color: palette.text, fontWeight: '600', fontSize: 14 },
  figure: { ...typeScale.number, color: palette.text, fontSize: 26 },
  labels: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.lg },
  caption: { color: palette.textMuted, fontSize: 13, flexShrink: 1 },
  running: { color: palette.accent, fontSize: 13, fontWeight: '700' },
  waiting: { color: palette.warning, fontSize: 13, fontWeight: '700' },
  task: {
    backgroundColor: palette.surface, borderRadius: radius.card, padding: spacing.xl,
    flexDirection: 'row', alignItems: 'center', gap: spacing.xl, marginTop: spacing.lg,
  },
  icon: { height: 36, width: 36, alignItems: 'center', justifyContent: 'center', borderRadius: radius.md },
  grow: { flex: 1, gap: spacing.sm },
  pressed: { opacity: 0.7 },
  identity: { flexDirection: 'row', alignItems: 'center', gap: spacing.lg, minWidth: 120, flex: 1 },
  amount: { color: palette.text, fontWeight: '700', fontSize: 15, fontVariant: ['tabular-nums'] },
  group: { gap: spacing.md, borderTopWidth: StyleSheet.hairlineWidth, borderColor: palette.border, paddingTop: spacing.xl },
  track: { backgroundColor: palette.track, height: 7, borderRadius: radius.round, overflow: 'hidden' },
  fill: { height: 7, borderRadius: radius.round },
});

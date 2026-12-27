import { Pressable, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import { workText } from '@/api/my-work';
import { Icon } from '@/components/icons';
import type { useMyWork } from '@/hooks/use-my-work';
import { t } from '@/lib/i18n';
import { radius, spacing, useStyles, type Palette } from '@/theme';

/** On the dashboard this opens the list. In the list the sections give their own totals. */
export function MyWork({ work, shortcut = false }: { work: ReturnType<typeof useMyWork>; shortcut?: boolean }) {
  const styles = useStyles(makeStyles);
  const word = workText(t);
  const { summary, checking, approvals, outcome } = work;
  const other = [
    approvals.length > 0 && word.bots(approvals.length),
    outcome.length > 0 && word.results(outcome.length),
  ].filter(Boolean).join(' · ');
  const body = (
    <View style={styles.body}>
      <Text style={styles.heading} accessibilityRole="header">{word.title}</Text>
      {summary.requests > 0 ? (
        <>
          <Text style={styles.total}>{word.summary(summary)}</Text>
          <Text style={styles.breakdown}>{word.breakdown(summary)}</Text>
        </>
      ) : !checking.length && (approvals.length > 0 || outcome.length > 0 || shortcut) ? (
        <Text style={styles.meta}>{word.empty}</Text>
      ) : null}
      {shortcut && !!other && <Text style={styles.meta}>{other}</Text>}
      {checking.length > 0 && <Text style={styles.meta}>{word.checking} {checking.join(' · ')}</Text>}
    </View>
  );
  if (!shortcut) return body;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityHint={t('phone.tabs.alerts')}
      onPress={() => router.push('/alerts')}
      style={({ pressed }) => [styles.shortcut, pressed && styles.pressed]}
    >
      {body}
      <Icon name="chevronRight" size={16} color={styles.meta.color} />
    </Pressable>
  );
}

const makeStyles = (palette: Palette) => StyleSheet.create({
  shortcut: {
    flexDirection: 'row',
    alignItems: 'center',
    borderRadius: radius.card,
    padding: spacing.lg,
    gap: spacing.sm,
    backgroundColor: palette.surface,
  },
  pressed: { backgroundColor: palette.surfaceRaised },
  body: { flexShrink: 1, flexGrow: 1, gap: spacing.xs },
  heading: { color: palette.textMuted, fontSize: 13, fontWeight: '600' },
  total: { color: palette.text, fontSize: 16, fontWeight: '700' },
  breakdown: { color: palette.warning, fontSize: 13, fontWeight: '600' },
  meta: { color: palette.textMuted, fontSize: 13 },
});

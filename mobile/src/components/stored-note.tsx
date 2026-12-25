import { StyleSheet, Text } from 'react-native';
import { useNow } from '@/hooks/use-now';
import { clockWords } from '@/lib/bot-report-view';
import { language, t } from '@/lib/i18n';
import { useStyles, type Palette } from '@/theme';

/** MC-545: says that what is shown was kept on the phone and when the computer sent it. Draws nothing once it answered. */
export function StoredNote({ at, inset = 0 }: { at: number | undefined; inset?: number }) {
  const styles = useStyles(makeStyles);
  const now = useNow(60_000, at !== undefined);
  if (at === undefined) return null;
  return (
    <Text accessibilityRole="text" style={[styles.note, { paddingHorizontal: inset }]} testID="stored-note">
      {t('phone.stored.note', { time: clockWords(at, now, t, language()) })}
    </Text>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    note: { color: palette.textMuted, fontSize: 12.5, lineHeight: 17 },
  });

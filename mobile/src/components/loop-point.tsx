// MC-578: 다음 루프 개선 on the phone. The one thing a finished loop taught waits here for the person: save it for the project's next
// loops, edited first if they like, or drop it. Mirrors native/windows/web/src/loops/LoopPoints.tsx, without the list of saved points,
// which stays on the computer.
import { memo, useEffect, useRef, useState } from 'react';
import { Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import { describeError } from '@/api/client';
import type { MobileLoop, MobileLoopPointAnswer } from '@/api/types';
import { StatusDot } from '@/components/status-dot';
import { Button, ErrorBanner } from '@/components/ui';
import { t } from '@/lib/i18n';
import { LOOP_POINT_CHARS, judgeName, pointFactWords, sanitizeDisplayText } from '@/lib/loops';
import { radius, spacing, toneColors, usePalette, useStyles, type Palette } from '@/theme';

/** The point and the ones the loop was given; nothing for a loop with neither. `answer` null: this phone may only read them. */
export const LoopPointCard = memo(function LoopPointCard({
  loop,
  disabled,
  answer,
}: {
  loop: MobileLoop;
  disabled: boolean;
  answer: ((said: MobileLoopPointAnswer) => Promise<void>) | null;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const [edit, setEdit] = useState<{ situation: string; action: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [usedOpen, setUsedOpen] = useState(false);
  const point = loop.nextLoopPoint;
  const used = loop.usedPoints ?? [];
  // A point found anew (the loop went on and ended again) is not the one being edited or answered.
  const shown = `${loop.id} ${point?.at ?? ''} ${point?.state ?? ''}`;
  const at = useRef<string | null>(shown);

  useEffect(() => {
    at.current = shown;
    setEdit(null);
    setBusy(false);
    setError(null);
    return () => {
      at.current = null;
    };
  }, [shown]);

  if (!point && used.length === 0) return null;
  const waiting = point?.state === 'proposed';
  const off = disabled || busy;
  const text = edit ?? { situation: point?.situation ?? '', action: point?.action ?? '' };
  const empty = text.situation.trim() === '' || text.action.trim() === '';
  const send = async (said: MobileLoopPointAnswer) => {
    if (!answer || off) return;
    const here = () => at.current === shown;
    setBusy(true);
    setError(null);
    try {
      await answer(said);
    } catch (caught: unknown) {
      if (here()) setError(describeError(caught));
    } finally {
      if (here()) setBusy(false);
    }
  };
  const field = (name: 'situation' | 'action', label: string) => (
    <View style={styles.field}>
      <Text style={styles.fieldLabel}>{label}</Text>
      {edit ? (
        <TextInput
          testID={`loop-point-${name}`}
          accessibilityLabel={label}
          style={styles.input}
          multiline
          maxLength={LOOP_POINT_CHARS}
          value={edit[name]}
          editable={!off}
          onChangeText={(value) => setEdit({ ...edit, [name]: value })}
        />
      ) : (
        <Text style={styles.body}>{sanitizeDisplayText(text[name])}</Text>
      )}
    </View>
  );
  const tone = toneColors(palette, waiting ? 'wait' : 'done');

  return (
    <View style={styles.card} testID="loop-point">
      <View style={styles.row}>
        {waiting ? <StatusDot tone="wait" /> : null}
        <Text style={styles.title}>{t('loop.ui.point.title')}</Text>
        <View style={styles.spacer} />
        {point ? (
          <View style={[styles.pill, { backgroundColor: tone.soft }]}>
            <Text style={[styles.pillText, { color: tone.ink }]}>
              {t(waiting ? 'loop.ui.point.chip.waiting' : 'loop.ui.point.chip.saved')}
            </Text>
          </View>
        ) : null}
      </View>
      {point ? (
        <>
          <Text style={styles.hint}>{t(waiting ? 'loop.ui.point.intro' : 'loop.ui.point.savedNote')}</Text>
          {field('situation', t('loop.ui.point.situation'))}
          {field('action', t('loop.ui.point.action'))}
          {point.evidence.length > 0 ? (
            <View style={styles.field}>
              <Text style={styles.fieldLabel}>{t('loop.ui.point.evidence')}</Text>
              {point.evidence.map((fact, index) => (
                <Text key={index} style={styles.body}>• {pointFactWords(fact, t)}</Text>
              ))}
            </View>
          ) : null}
          {waiting && point.agent ? (
            <Text style={styles.hint}>{t('loop.ui.point.foundBy', { agent: judgeName(point.agent) })}</Text>
          ) : null}
        </>
      ) : null}
      {answer && waiting ? (
        <View style={styles.actions}>
          <Button
            compact
            tone="primary"
            label={t('loop.ui.point.save')}
            disabled={off || empty}
            onPress={() => void send({ save: true, situation: text.situation.trim(), action: text.action.trim() })}
          />
          <Button
            compact
            label={t(edit ? 'loop.ui.point.cancelEdit' : 'loop.ui.point.edit')}
            disabled={off}
            onPress={() => setEdit(edit ? null : text)}
          />
          <Button compact label={t('loop.ui.point.drop')} disabled={off} onPress={() => void send({ save: false })} />
        </View>
      ) : null}
      {error ? <ErrorBanner message={error} /> : null}

      {used.length > 0 ? (
        <>
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ expanded: usedOpen }}
            onPress={() => setUsedOpen((open) => !open)}
            style={({ pressed }) => pressed && styles.pressed}
          >
            <Text style={styles.usedLabel}>
              {usedOpen ? '▾' : '▸'} {t('loop.ui.point.used', { count: used.length })}
            </Text>
          </Pressable>
          {usedOpen
            ? used.map((one) => (
                <Text key={one.id} style={styles.usedPoint}>
                  {sanitizeDisplayText(one.text)}
                </Text>
              ))
            : null}
        </>
      ) : null}
    </View>
  );
});

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    card: {
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: radius.card,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.md,
      padding: spacing.xl,
    },
    row: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    spacer: { flex: 1 },
    title: { color: palette.text, fontSize: 14, fontWeight: '700' },
    hint: { color: palette.textFaint, fontSize: 12, lineHeight: 17 },
    field: { gap: spacing.xs },
    fieldLabel: { color: palette.textFaint, fontSize: 11.5, fontWeight: '700' },
    body: { color: palette.text, fontSize: 13, lineHeight: 19 },
    input: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      color: palette.text,
      fontSize: 13.5,
      lineHeight: 19,
      minHeight: 60,
      padding: spacing.md,
      textAlignVertical: 'top',
    },
    actions: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    usedLabel: { color: palette.textMuted, fontSize: 13, fontWeight: '600' },
    usedPoint: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      color: palette.text,
      fontSize: 13,
      lineHeight: 19,
      padding: spacing.md,
    },
    pressed: { opacity: 0.72 },
    pill: { borderRadius: radius.round, paddingHorizontal: spacing.md, paddingVertical: spacing.xs },
    pillText: { fontSize: 11.5, fontWeight: '700' },
  });

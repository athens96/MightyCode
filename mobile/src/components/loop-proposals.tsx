// MC-573: 개선 방향 제안 on the phone. A better way another agent sees for the person's goal waits here for their word: do it, leave it,
// or have this loop take every later one by itself. Mirrors native/windows/web/src/loops/LoopProposals.tsx.
import { memo, useEffect, useRef, useState, type ReactNode } from 'react';
import { Linking, Pressable, StyleSheet, Switch, Text, View } from 'react-native';
import { describeError } from '@/api/client';
import type { MobileLoop, MobileLoopProposal, MobileLoopProposalAnswer } from '@/api/types';
import { StatusDot } from '@/components/status-dot';
import { Button, ErrorBanner } from '@/components/ui';
import { t } from '@/lib/i18n';
import {
  improvementChip,
  isFinished,
  judgeName,
  proposalChip,
  proposalStageWords,
  sanitizeDisplayText,
  waitingProposals,
} from '@/lib/loops';
import type { Tone } from '@/lib/status-tone';
import { radius, spacing, toneColors, usePalette, useStyles, type Palette } from '@/theme';

function Field({ label, children }: { label: string; children: ReactNode }) {
  const styles = useStyles(makeStyles);
  return (
    <View style={styles.field}>
      <Text style={styles.fieldLabel}>{label}</Text>
      {children}
    </View>
  );
}

function ToneChip({ label, tone }: { label: string; tone: Tone }) {
  const styles = useStyles(makeStyles);
  const colors = toneColors(usePalette(), tone);
  return (
    <View style={[styles.pill, { backgroundColor: colors.soft }]}>
      <Text style={[styles.pillText, { color: colors.ink }]}>{label}</Text>
    </View>
  );
}

/** The proposal in the person's words: why, what changes, the other ways and where it comes from. */
function ProposalFields({ proposal }: { proposal: MobileLoopProposal }) {
  const styles = useStyles(makeStyles);
  return (
    <>
      <Field label={t('loop.ui.propose.why')}>
        <Text style={styles.body}>{sanitizeDisplayText(proposal.why)}</Text>
      </Field>
      <Field label={t('loop.ui.propose.change')}>
        <Text style={styles.body}>{sanitizeDisplayText(proposal.change)}</Text>
      </Field>
      {proposal.others.length > 0 ? (
        <Field label={t('loop.ui.propose.others')}>
          {proposal.others.map((other, index) => (
            <Text key={index} style={styles.body}>• {sanitizeDisplayText(other)}</Text>
          ))}
        </Field>
      ) : null}
      {proposal.sources.length > 0 ? (
        <Field label={t('loop.ui.propose.sources')}>
          {proposal.sources.map((source, index) => {
            const { url } = source;
            return (
              <Text key={index} style={styles.body}>
                •{' '}
                <Text
                  style={url ? styles.link : styles.strong}
                  {...(url
                    ? {
                        accessibilityRole: 'link' as const,
                        accessibilityHint: url,
                        onPress: () => void Linking.openURL(url).catch(() => undefined),
                      }
                    : {})}
                >
                  {sanitizeDisplayText(source.name)}
                </Text>
                {' — '}
                {sanitizeDisplayText(source.lesson)}
              </Text>
            );
          })}
        </Field>
      ) : null}
    </>
  );
}

/** The loop's proposals; nothing for a loop that looks for none, or before it looked. `answer` null: this phone may only read them. */
export const LoopProposalsCard = memo(function LoopProposalsCard({
  loop,
  disabled,
  answer,
}: {
  loop: MobileLoop;
  disabled: boolean;
  answer: ((said: MobileLoopProposalAnswer) => Promise<void>) | null;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pastOpen, setPastOpen] = useState(false);
  const mounted = useRef(true);
  const shownLoop = useRef(loop.id);

  useEffect(() => {
    shownLoop.current = loop.id;
    setBusy(false);
    setError(null);
    setPastOpen(false);
  }, [loop.id]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const { proposals } = loop;
  if (!proposals) return null;
  const { asks, autoAccept: auto } = proposals;
  const waiting = waitingProposals(loop);
  const past = proposals.items.filter((p) => !waiting.includes(p));
  if (waiting.length === 0 && past.length === 0 && asks.length === 0 && !auto) return null;

  const off = disabled || busy;
  const send = async (said: MobileLoopProposalAnswer) => {
    if (!answer || off) return;
    const target = loop.id;
    const here = () => mounted.current && shownLoop.current === target;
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
  // Who looked: beside the proposals it brought.
  const lookedBy = (proposal: MobileLoopProposal) => {
    const ask = asks.find((a) => a.stage === proposal.stage && a.round === proposal.round && a.outcome === 'found');
    return ask?.agent ? t('loop.ui.propose.by', { agent: judgeName(ask.agent) }) : '';
  };

  return (
    <View style={styles.card} testID="loop-proposals">
      <View style={styles.row}>
        {waiting.length > 0 ? <StatusDot tone="wait" /> : null}
        <Text style={styles.title}>{t('loop.ui.propose.title')}</Text>
        <View style={styles.spacer} />
        {waiting.length > 0 ? (
          <ToneChip label={t('loop.ui.propose.chip.waiting')} tone="wait" />
        ) : auto ? (
          <ToneChip label={t('loop.ui.propose.chip.auto')} tone="done" />
        ) : null}
      </View>
      {waiting.length > 0 ? <Text style={styles.hint}>{t('loop.ui.propose.intro')}</Text> : null}

      {waiting.map((proposal) => (
        <View key={proposal.id} style={styles.proposal} testID="loop-proposal-waiting">
          <Text style={styles.proposalTitle}>{sanitizeDisplayText(proposal.title)}</Text>
          <Text style={styles.hint}>{[proposalStageWords(proposal, t), lookedBy(proposal)].filter(Boolean).join(' · ')}</Text>
          <ProposalFields proposal={proposal} />
          {answer ? (
            <View style={styles.actions}>
              <Button
                compact
                tone="primary"
                label={t('loop.ui.propose.accept')}
                disabled={off}
                onPress={() => void send({ proposalId: proposal.id, accept: true })}
              />
              <Button
                compact
                label={t('loop.ui.propose.decline')}
                disabled={off}
                onPress={() => void send({ proposalId: proposal.id, accept: false })}
              />
            </View>
          ) : null}
        </View>
      ))}

      {answer && waiting.length > 0 ? (
        <View style={styles.field}>
          <Button label={t('loop.ui.propose.auto')} busy={busy} disabled={off} onPress={() => void send({ auto: true })} />
          <Text style={styles.hint}>{t('loop.ui.propose.autoHelp')}</Text>
        </View>
      ) : null}
      {answer && waiting.length === 0 && !isFinished(loop) ? (
        <View style={styles.row}>
          <Text style={styles.switchLabel}>{t('loop.ui.propose.auto')}</Text>
          <Switch
            testID="loop-proposal-auto-switch"
            accessibilityLabel={t('loop.ui.propose.auto')}
            value={auto}
            disabled={off}
            trackColor={{ true: palette.accent, false: palette.track }}
            onValueChange={(next) => void send({ auto: next })}
          />
        </View>
      ) : null}
      {error ? <ErrorBanner message={error} /> : null}

      {past.length > 0 ? (
        <>
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ expanded: pastOpen }}
            onPress={() => setPastOpen((open) => !open)}
            style={({ pressed }) => pressed && styles.pressed}
          >
            <Text style={styles.pastLabel}>
              {pastOpen ? '▾' : '▸'} {t('loop.ui.propose.past', { count: past.length })}
            </Text>
          </Pressable>
          {pastOpen
            ? past.map((proposal) => {
                const chip = proposalChip(proposal, t);
                const done = loop.improvements?.find((i) => i.proposal === proposal.id);
                const came = done ? improvementChip(done, t) : undefined;
                return (
                  <View key={proposal.id} style={styles.proposal}>
                    <Text style={styles.proposalTitle}>{sanitizeDisplayText(proposal.title)}</Text>
                    <View style={styles.row}>
                      <ToneChip label={chip.label} tone={chip.tone} />
                      {came ? <ToneChip label={came.label} tone={came.tone} /> : null}
                      <Text style={styles.hint}>{proposalStageWords(proposal, t)}</Text>
                    </View>
                    <ProposalFields proposal={proposal} />
                  </View>
                );
              })
            : null}
        </>
      ) : null}
      {asks
        .filter((ask) => ask.outcome !== 'found')
        .map((ask) => (
          <Text key={ask.stage + ask.round} style={styles.hint}>
            {proposalStageWords(ask, t)} · {t(ask.outcome === 'nothing' ? 'loop.ui.propose.nothing' : 'loop.ui.propose.unavailable')}
            {ask.agent ? ` · ${judgeName(ask.agent)}` : ''}
            {ask.outcome !== 'nothing' && ask.reason ? `: ${sanitizeDisplayText(ask.reason)}` : ''}
          </Text>
        ))}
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
    proposal: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.md,
      padding: spacing.lg,
    },
    proposalTitle: { color: palette.text, fontSize: 14.5, fontWeight: '700', lineHeight: 20 },
    field: { gap: spacing.xs },
    fieldLabel: { color: palette.textFaint, fontSize: 11.5, fontWeight: '700' },
    body: { color: palette.text, fontSize: 13, lineHeight: 19 },
    strong: { color: palette.text, fontWeight: '600' },
    link: { color: palette.accent, fontWeight: '600' },
    actions: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    switchLabel: { color: palette.text, flex: 1, fontSize: 13.5 },
    pastLabel: { color: palette.textMuted, fontSize: 13, fontWeight: '600' },
    pressed: { opacity: 0.72 },
    pill: { borderRadius: radius.round, paddingHorizontal: spacing.md, paddingVertical: spacing.xs },
    pillText: { fontSize: 11.5, fontWeight: '700' },
  });

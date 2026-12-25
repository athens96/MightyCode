// MC-492: a bot's one-time requests on the phone, the desktop's two cards (shell/OnceRequests.tsx): the draft the bot proposed in its
// chat (nothing is watched until 이대로 시작; 취소 registers nothing; what to change is said in the chat) and a request's card on the
// bot screen (how it stands, its last and next look, how it ended, 이 부탁만 취소 while it waits). The computer's bot_once.rs makes
// both and does what is pressed, by the desktop's own rules.
import { useEffect, useState } from 'react';
import { Linking, Platform, ScrollView, StyleSheet, Switch, Text, View } from 'react-native';
import { describeError } from '@/api/client';
import type { BotOnceAct, MobileBot, MobileOnceDraft, MobileOnceRequest } from '@/api/types';
import { BotsPoller } from '@/components/bots-poller';
import { openBotPane } from '@/components/bots';
import { ConfirmDialog } from '@/components/sheets';
import { StatusDot } from '@/components/status-dot';
import { Button } from '@/components/ui';
import { useNow } from '@/hooks/use-now';
import { useBotsClient } from '@/hooks/use-stored';
import {
  ONCE_STATUS_KEYS,
  ONCE_STATUS_TONES,
  askFill,
  canStartOnce,
  chatGaps,
  fixPrompt,
  onceLines,
  onceOpen,
  takeFill,
} from '@/lib/bot-once';
import { timeWords } from '@/lib/bots';
import { language, t } from '@/lib/i18n';
import { refreshBots, useBotsStore } from '@/store/bots';
import { showToast } from '@/store/toast';
import { radius, spacing, toneColors, useStyles, usePalette, type Palette } from '@/theme';

/** One press on a card, its answer said as a toast (the desktop's note, or why it was refused), then the bots read again. */
function useOnceAct(hostId: string, handle: string) {
  const client = useBotsClient(hostId);
  const [busy, setBusy] = useState<string | null>(null);
  const act = (name: string, what: BotOnceAct, after?: () => void) => {
    if (!client || busy) return;
    setBusy(name);
    client
      .botOnce(handle, what)
      .then((answer) => showToast(answer.note ?? t('automation.form.saved'), 'success'))
      .catch((error: unknown) => showToast(describeError(error), 'error'))
      .finally(() => {
        setBusy(null);
        after?.();
        refreshBots(hostId);
      });
  };
  return { ready: !!client, busy, act };
}

/**
 * The draft the bot proposed: its sentence and facts, what it still asks, its warnings, 이대로 시작 / 고치기 / 취소. Only the proposed
 * end's yes is answered here; anything else it asks is answered in the chat, where the bot shows the card again. `onFix` fills the
 * chat's box (in the chat); without it 고치기 opens the chat with the words in its box.
 */
export function OnceDraftCard({
  hostId,
  bot,
  draft,
  onFix,
}: {
  hostId: string;
  bot: Pick<MobileBot, 'id' | 'handle'>;
  draft: MobileOnceDraft;
  onFix?: (words: string) => void;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const { ready, busy, act } = useOnceAct(hostId, bot.handle);
  const [confirmed, setConfirmed] = useState(false);
  const confirm = draft.gaps.find((gap) => gap.kind === 'confirmUntil');
  const inChat = chatGaps(draft);
  const startable = canStartOnce(draft, confirmed);
  const fix = () => {
    const words = fixPrompt(draft, t);
    if (onFix) onFix(words);
    else {
      askFill(bot.id, words);
      openBotPane(hostId, bot.id);
    }
  };
  return (
    <View style={styles.card} testID="once-draft">
      <View style={styles.head}>
        <StatusDot tone="wait" />
        <Text accessibilityRole="header" style={styles.title}>
          {t('botOnce.title')}
        </Text>
      </View>
      <Text style={styles.summary}>{draft.summary}</Text>
      {draft.facts.map((fact) => (
        <Text key={fact} style={styles.line}>
          • {fact}
        </Text>
      ))}
      {confirm ? (
        <View style={styles.ask} testID="once-confirm-until">
          <Text style={styles.askText}>{confirm.ask}</Text>
          <View style={styles.switchRow}>
            <Switch
              value={confirmed}
              onValueChange={setConfirmed}
              trackColor={{ false: palette.track, true: palette.accent }}
              thumbColor={Platform.OS === 'android' ? palette.onStatus : undefined}
              ios_backgroundColor={palette.track}
              accessibilityLabel={`${confirm.ask} ${t('botOnce.ask.yes')}`}
            />
            <Text style={styles.line}>{t('botOnce.ask.yes')}</Text>
          </View>
        </View>
      ) : null}
      {inChat.map((gap) => (
        <Text key={gap.kind} style={styles.askText} testID="once-ask">
          {gap.ask}
        </Text>
      ))}
      {inChat.length > 0 ? <Text style={styles.line}>{t('phone.bots.once.answerInChat')}</Text> : null}
      {draft.looking ? (
        <Text accessibilityLiveRegion="polite" style={styles.line}>
          {t('botOnce.checking')}
        </Text>
      ) : null}
      {draft.warnings.map((warning) => (
        <Text key={warning} style={styles.warning} testID="once-warning">
          {warning}
        </Text>
      ))}
      <View style={styles.actions}>
        <Button
          compact
          tone="primary"
          label={t('botOnce.start')}
          busy={busy === 'start'}
          disabled={!ready || busy !== null || !startable}
          onPress={() => act('start', { verb: 'once-start', id: draft.id, ...(confirm && confirmed ? { confirmUntil: true } : {}) })}
        />
        <Button compact label={t('botOnce.fix')} disabled={busy !== null} onPress={fix} />
        <Button
          compact
          label={t('botOnce.cancel')}
          busy={busy === 'dismiss'}
          disabled={!ready || busy !== null}
          onPress={() => act('dismiss', { verb: 'once-dismiss', id: draft.id })}
        />
      </View>
    </View>
  );
}

/** One request: what it waits for, its looks or how it ended, the question it answers, its result's source, and 이 부탁만 취소. */
export function OnceRequestCard({
  hostId,
  handle,
  card,
}: {
  hostId: string;
  handle: string;
  card: MobileOnceRequest;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const now = useNow(60_000);
  const { ready, busy, act } = useOnceAct(hostId, handle);
  const [asking, setAsking] = useState(false);
  const tone = ONCE_STATUS_TONES[card.status];
  const when = (at: string) => timeWords(at, new Date(now), language(), t) ?? '';
  const source = card.result?.url;
  const pane = card.pane;
  return (
    <View style={styles.card} testID="once-request">
      <View style={styles.head}>
        <StatusDot tone={tone} />
        <Text numberOfLines={2} style={styles.title}>
          {card.place}
        </Text>
        <View style={styles.spacer} />
        <Text style={[styles.status, { color: toneColors(palette, tone).ink }]} testID="once-status">
          {t(ONCE_STATUS_KEYS[card.status])}
        </Text>
      </View>
      {onceLines(card, t, when).map((line) => (
        <Text key={line} style={styles.line}>
          {line}
        </Text>
      ))}
      {card.question ? <Text style={styles.line}>{t('botOnce.wait.asked', { question: card.question })}</Text> : null}
      <View style={styles.actions}>
        {source ? <Button compact label={t('botOnce.wait.source')} accessibilityHint={source} onPress={() => void Linking.openURL(source)} /> : null}
        {pane ? <Button compact label={t('botOnce.wait.question')} onPress={() => openBotPane(hostId, pane)} /> : null}
        {onceOpen(card) ? (
          <Button
            compact
            label={t('botOnce.wait.cancel')}
            busy={busy === 'cancel'}
            disabled={!ready || busy !== null}
            onPress={() => setAsking(true)}
          />
        ) : null}
      </View>
      <ConfirmDialog
        visible={asking}
        title={t('botOnce.wait.cancel')}
        description={t('botOnce.wait.cancelWhat')}
        confirmLabel={t('botOnce.wait.cancel')}
        destructive
        busy={busy === 'cancel'}
        onConfirm={() => act('cancel', { verb: 'once-cancel', key: card.key }, () => setAsking(false))}
        onCancel={() => setAsking(false)}
      />
    </View>
  );
}

/**
 * The draft a bot's chat waits to have confirmed, above the chat on the phone as on the desktop; nothing for any other pane, or from
 * an older computer. 고치기 fills the chat's box (`onFix`), and words 고치기 left on the bot screen fill it once the chat opens. While
 * the address is being looked at, the bots are read again soon so the card moves on its own.
 */
export function OnceInChat({ hostId, paneId, onFix }: { hostId: string; paneId: string; onFix: (words: string) => void }) {
  const styles = useStyles(makeStyles);
  const bot = useBotsStore((store) => store.hosts[hostId]?.data?.bots.find((b) => b.id === paneId));
  const draft = bot?.home?.onceDraft;
  useEffect(() => {
    const words = takeFill(paneId);
    if (words) onFix(words);
    // Once, when the chat opens (a later `onFix` is the same box).
  }, [paneId]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!bot || !draft) return null;
  return (
    <ScrollView style={styles.dock} contentContainerStyle={styles.dockContent} keyboardShouldPersistTaps="handled">
      {draft.looking ? <BotsPoller hostId={hostId} everyMs={3_000} /> : null}
      <OnceDraftCard hostId={hostId} bot={bot} draft={draft} onFix={onFix} />
    </ScrollView>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    card: {
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: radius.card,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.sm,
      padding: spacing.xl,
    },
    head: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    spacer: { flex: 1 },
    title: { color: palette.text, flexShrink: 1, fontSize: 14.5, fontWeight: '700' },
    status: { fontSize: 12.5, fontWeight: '700' },
    summary: { color: palette.text, fontSize: 14, lineHeight: 20 },
    line: { color: palette.textMuted, fontSize: 12.5, lineHeight: 17 },
    ask: { gap: spacing.xs },
    askText: { color: palette.text, fontSize: 13.5, fontWeight: '600', lineHeight: 19 },
    switchRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    warning: { color: palette.text, fontSize: 12.5, lineHeight: 17 },
    actions: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.md, marginTop: spacing.sm },
    dock: { flexGrow: 0, maxHeight: 320 },
    dockContent: { paddingHorizontal: spacing.lg, paddingVertical: spacing.sm },
  });

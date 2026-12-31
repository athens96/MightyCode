import { useEffect, useMemo, useState } from 'react';
import {
  ActivityIndicator,
  KeyboardAvoidingView,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Switch,
  Text,
  TextInput,
  View,
} from 'react-native';
import { Stack, router, useLocalSearchParams } from 'expo-router';
import { describeError, isAbortError } from '@/api/client';
import type { MobileLoopUsedPoint } from '@/api/types';
import { Icon } from '@/components/icons';
import { Button, Chip, EmptyState, ErrorBanner } from '@/components/ui';
import { useCapabilities, useRunsAntigravity } from '@/hooks/use-capabilities';
import { hasCapability, newPaneProviders } from '@/lib/capabilities';
import { t } from '@/lib/i18n';
import {
  DEFAULT_AFTER,
  LOOP_JUDGES,
  LOOP_LENSES,
  LOOP_RUBRIC_CHARS,
  MAXIMUM_IMPROVE_ROUNDS,
  addCustomCriterion,
  buildMobileLoopStartPayload,
  criterionDetail,
  editDraftCriterionText,
  formFromDraft,
  lensWords,
  parseLoop,
  parseLoopDraft,
  removeDraftCriterion,
  sanitizeDisplayText,
  toggleDraftCriterion,
  toggleLens,
  type LoopAfter,
  type LoopDraftForm,
} from '@/lib/loops';
import { useHostsStore } from '@/store/hosts';
import { useHostClient, useHostState } from '@/store/live';
import { refreshLoops, useLoopsStore } from '@/store/loops';
import { showToast } from '@/store/toast';
import {
  layout,
  monoText,
  providerIsBeta,
  providerLabel,
  radius,
  spacing,
  usePalette,
  useStyles,
  type Palette,
} from '@/theme';

/** MC-573: what happens to the better ways another agent proposes. */
const PROPOSE_CHOICES: readonly { value: NonNullable<LoopAfter['propose']>; labelKey: string }[] = [
  { value: 'ask', labelKey: 'loop.ui.create.proposeAsk' },
  { value: 'auto', labelKey: 'loop.ui.create.proposeAuto' },
  { value: 'off', labelKey: 'loop.ui.create.proposeOff' },
];

/**
 * Mobile loop creation screen (parity with desktop LoopCreateSheet): choose workspace & agent,
 * enter goal, review/toggle/edit/add executable criteria proposed by the host, configure
 * post-pass improvements & independent judge, set iteration/time limits, and launch the loop.
 */
export default function LoopCreateScreen() {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const { hostId, workspaceId: initialWorkspaceId, goal: initialGoalParam } = useLocalSearchParams<{
    hostId: string;
    workspaceId?: string;
    goal?: string;
  }>();
  const host = useHostsStore((state) => state.hosts.find((entry) => entry.id === hostId));
  const state = useHostState(hostId);
  const client = useHostClient(hostId);
  const capabilities = useCapabilities(hostId, client);
  const antigravity = useRunsAntigravity(hostId);
  const applyRecord = useLoopsStore((store) => store.applyRecord);
  const canControl = hasCapability(capabilities, 'loopControl');
  // MC-573: an older computer refuses a start that asks for better ways.
  const canPropose = hasCapability(capabilities, 'loopProposals');
  // MC-578: nor does it name the saved points or take a rubric.
  const canImprove = hasCapability(capabilities, 'loopImprove');
  const workspaces = state?.workspaces ?? [];
  const providers = useMemo(() => newPaneProviders(capabilities), [capabilities]);

  const [workspaceId, setWorkspaceId] = useState<string>(
    () => (initialWorkspaceId && workspaces.some((w) => w.id === initialWorkspaceId) ? initialWorkspaceId : workspaces[0]?.id ?? ''),
  );
  const [agent, setAgent] = useState<string>(() => providers[0] ?? 'claude');
  const [form, setForm] = useState<LoopDraftForm | null>(null);
  const [draftWorkspaceId, setDraftWorkspaceId] = useState<string | null>(null);
  const [draftRetryKey, setDraftRetryKey] = useState(0);
  const [after, setAfter] = useState<LoopAfter>(DEFAULT_AFTER);
  const [points, setPoints] = useState<MobileLoopUsedPoint[]>([]);
  const [usePoints, setUsePoints] = useState(true);
  const [custom, setCustom] = useState({ description: '', command: '', folder: '' });
  const [cmdError, setCmdError] = useState<string | null>(null);
  const [draftLoading, setDraftLoading] = useState(false);
  const [draftError, setDraftError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (workspaces.length > 0 && (!workspaceId || !workspaces.some((w) => w.id === workspaceId))) {
      const preferred =
        initialWorkspaceId && workspaces.some((w) => w.id === initialWorkspaceId)
          ? initialWorkspaceId
          : workspaces[0]!.id;
      setWorkspaceId(preferred);
    }
  }, [initialWorkspaceId, workspaceId, workspaces]);

  useEffect(() => {
    if (providers.length > 0 && !providers.includes(agent as (typeof providers)[number])) {
      setAgent(providers[0]!);
    }
  }, [agent, providers]);

  useEffect(() => {
    if (!client || !canControl || !workspaceId) return undefined;
    const controller = new AbortController();
    const targetWorkspaceId = workspaceId;
    setDraftLoading(true);
    setDraftError(null);
    client
      .loopDraft(targetWorkspaceId, initialGoalParam ?? '', controller.signal)
      .then((raw) => {
        if (controller.signal.aborted) return;
        const draft = parseLoopDraft(raw);
        setDraftWorkspaceId(targetWorkspaceId);
        setPoints(draft.usedPoints ?? []);
        setForm((before) => {
          const next = formFromDraft(draft, before?.goal ?? initialGoalParam ?? '');
          if (!before) return next;
          const usedIds = new Set(next.criteria.map((c) => c.id));
          let seq = next.criteria.length + 1;
          const customKept = before.criteria
            .filter((c) => c.custom)
            .map((c) => {
              if (!usedIds.has(c.id)) {
                usedIds.add(c.id);
                return c;
              }
              while (usedIds.has(`cmd-${seq}`)) seq += 1;
              const id = `cmd-${seq}`;
              usedIds.add(id);
              return { ...c, id };
            });
          return {
            ...next,
            criteria: [...next.criteria, ...customKept],
            maxIterations: before.maxIterations,
            maxMinutes: before.maxMinutes,
          };
        });
      })
      .catch((caught: unknown) => {
        if (controller.signal.aborted || isAbortError(caught)) return;
        setDraftError(describeError(caught));
      })
      .finally(() => {
        if (!controller.signal.aborted) setDraftLoading(false);
      });
    return () => controller.abort();
  }, [canControl, client, draftRetryKey, initialGoalParam, workspaceId]);

  if (!hostId || !host) {
    return <EmptyState title={t('phone.workspaces.hostNotFound.title')} icon="hosts" />;
  }

  if (!canControl) {
    return (
      <View style={styles.screen}>
        <Stack.Screen options={{ title: t('loop.ui.create.title') }} />
        <View style={styles.content}>
          <Text style={styles.note}>{t('phone.loops.update', { host: state?.hostName || host.name })}</Text>
        </View>
      </View>
    );
  }

  if (workspaces.length === 0) {
    return (
      <View style={styles.screen}>
        <Stack.Screen options={{ title: t('loop.ui.create.title') }} />
        <EmptyState title={t('loop.ui.noWorkspaceToStart')} icon="loops" />
      </View>
    );
  }

  const formReady = form !== null && draftWorkspaceId === workspaceId;

  const addCommand = () => {
    if (!form || !formReady) return;
    const res = addCustomCriterion(form, custom);
    if (!res.ok) {
      setCmdError(t(res.errorKey));
      return;
    }
    setForm(res.form);
    setCustom({ description: '', command: '', folder: '' });
    setCmdError(null);
    setError(null);
  };

  const start = async () => {
    if (!client || !form || !formReady || draftLoading || busy) return;
    const built = buildMobileLoopStartPayload(
      { workspaceId, agent },
      form,
      canPropose ? after : { ...after, propose: 'off' },
      !canImprove || points.length === 0 || usePoints,
    );
    if (!built.ok) {
      setError(t(built.errorKey));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const raw = await client.loopStart(built.payload);
      const started = parseLoop(raw);
      if (started) applyRecord(hostId, started);
      showToast(t('phone.loops.toast.started'), 'success');
      refreshLoops(hostId);
      if (started?.id) {
        router.replace(`/host/${encodeURIComponent(hostId)}/loop/${encodeURIComponent(started.id)}`);
      } else if (router.canGoBack()) {
        router.back();
      } else {
        router.replace('/loops');
      }
    } catch (caught: unknown) {
      setError(describeError(caught));
    } finally {
      setBusy(false);
    }
  };

  const roundChoices = Array.from({ length: MAXIMUM_IMPROVE_ROUNDS + 1 }, (_, i) => i);

  return (
    <KeyboardAvoidingView
      style={styles.screen}
      behavior={Platform.OS === 'ios' ? 'padding' : undefined}
    >
      <Stack.Screen options={{ title: t('loop.ui.create.title') }} />
      <ScrollView
        contentContainerStyle={styles.content}
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="on-drag"
      >
        <View style={styles.card}>
          <Text style={styles.sectionLabel}>{t('loop.ui.create.where')}</Text>
          <Text style={styles.fieldLabel}>{t('loop.ui.create.workspace')}</Text>
          <View style={styles.chips}>
            {workspaces.map((ws) => (
              <Chip
                key={ws.id}
                label={sanitizeDisplayText(ws.name)}
                color={palette.accent}
                selected={workspaceId === ws.id}
                disabled={busy}
                onPress={() => {
                  setWorkspaceId(ws.id);
                  setError(null);
                }}
              />
            ))}
          </View>

          <Text style={styles.fieldLabel}>{t('loop.ui.create.agent')}</Text>
          <View style={styles.chips}>
            {providers.map((provider) => (
              <Chip
                key={provider}
                label={providerLabel(provider, antigravity)}
                beta={providerIsBeta(provider)}
                color={palette.accent}
                selected={agent === provider}
                disabled={busy}
                onPress={() => setAgent(provider)}
              />
            ))}
          </View>
          <Text style={styles.hint}>{t('loop.ui.create.botNote')}</Text>
        </View>

        {draftError ? (
          <View style={styles.listGap}>
            <ErrorBanner message={draftError} />
            <View style={styles.actions}>
              <Button
                compact
                label={t('phone.files.retry')}
                disabled={draftLoading || busy}
                onPress={() => setDraftRetryKey((n) => n + 1)}
              />
            </View>
          </View>
        ) : draftLoading && !formReady ? (
          <View style={styles.loadingBox}>
            <ActivityIndicator color={palette.accent} size="small" />
            <Text style={styles.note}>{t('phone.loops.loading')}</Text>
          </View>
        ) : form && formReady ? (
          <>
            <View style={styles.card}>
              <Text style={styles.sectionLabel}>{t('loop.ui.create.goal')}</Text>
              <TextInput
                testID="loop-create-goal"
                style={styles.goalInput}
                value={form.goal}
                onChangeText={(next) => {
                  setForm({ ...form, goal: next });
                  setError(null);
                }}
                placeholder={t('loop.ui.create.goalPlaceholder')}
                placeholderTextColor={palette.textFaint}
                multiline
                editable={!busy}
                textAlignVertical="top"
              />
            </View>

            <View style={styles.card}>
              <Text style={styles.sectionLabel}>{t('loop.ui.create.criteria')}</Text>
              <View style={styles.listGap}>
                {form.criteria.map((c) => {
                  const detail = criterionDetail(c, t);
                  return (
                    <View key={c.id} style={[styles.criterionRow, !c.enabled && styles.criterionOff]}>
                      <Pressable
                        testID={`loop-create-check-${c.id}`}
                        accessibilityRole="checkbox"
                        accessibilityLabel={sanitizeDisplayText(c.text)}
                        accessibilityState={{ checked: c.enabled }}
                        hitSlop={spacing.md}
                        disabled={busy}
                        onPress={() => {
                          setForm(toggleDraftCriterion(form, c.id));
                          setError(null);
                        }}
                        style={[styles.checkbox, c.enabled && { backgroundColor: palette.accent, borderColor: palette.accent }]}
                      >
                        {c.enabled ? <Icon name="check" color={palette.onAccent} size={13} strokeWidth={2.6} /> : null}
                      </Pressable>
                      <View style={styles.criterionBody}>
                        <TextInput
                          style={styles.criterionInput}
                          value={c.text}
                          editable={!busy}
                          onChangeText={(next) => setForm(editDraftCriterionText(form, c.id, next))}
                        />
                        {detail ? (
                          <Text numberOfLines={2} style={styles.monoLine}>
                            {sanitizeDisplayText(detail)}
                          </Text>
                        ) : null}
                      </View>
                      {c.custom ? (
                        <Pressable
                          testID={`loop-create-remove-${c.id}`}
                          accessibilityRole="button"
                          accessibilityLabel={t('loop.ui.create.removeCriterion')}
                          hitSlop={spacing.md}
                          disabled={busy}
                          onPress={() => setForm(removeDraftCriterion(form, c.id))}
                          style={styles.removeBtn}
                        >
                          <Icon name="close" color={palette.textMuted} size={15} />
                        </Pressable>
                      ) : null}
                    </View>
                  );
                })}
              </View>

              <View style={styles.addBox}>
                <Text style={styles.fieldLabel}>{t('loop.ui.create.addCommand')}</Text>
                <TextInput
                  testID="loop-create-add-description"
                  style={styles.input}
                  value={custom.description}
                  editable={!busy}
                  placeholder={t('loop.ui.create.addDescription')}
                  placeholderTextColor={palette.textFaint}
                  onChangeText={(description) => {
                    setCustom({ ...custom, description });
                    setCmdError(null);
                  }}
                />
                <TextInput
                  testID="loop-create-cmd-input"
                  style={[styles.input, styles.monoInput]}
                  value={custom.command}
                  editable={!busy}
                  autoCapitalize="none"
                  autoCorrect={false}
                  placeholder={t('loop.ui.create.addCommandField')}
                  placeholderTextColor={palette.textFaint}
                  onChangeText={(command) => {
                    setCustom({ ...custom, command });
                    setCmdError(null);
                  }}
                />
                <TextInput
                  testID="loop-create-add-folder"
                  style={[styles.input, styles.monoInput]}
                  value={custom.folder}
                  editable={!busy}
                  autoCapitalize="none"
                  autoCorrect={false}
                  placeholder={t('loop.ui.create.addFolder')}
                  placeholderTextColor={palette.textFaint}
                  onChangeText={(folder) => {
                    setCustom({ ...custom, folder });
                    setCmdError(null);
                  }}
                />
                {cmdError ? <ErrorBanner message={cmdError} /> : null}
                <View style={styles.actions}>
                  <Button
                    compact
                    label={t('loop.ui.create.addCommandButton')}
                    disabled={busy || custom.command.trim().length === 0}
                    onPress={addCommand}
                  />
                </View>
              </View>
            </View>

            <View style={styles.card} testID="loop-create-review">
              <Text style={styles.sectionLabel}>{t('loop.ui.create.review')}</Text>

              <Text style={styles.fieldLabel}>{t('loop.ui.create.judge')}</Text>
              <View style={styles.chips}>
                <Chip
                  label={t('loop.ui.create.judgeAuto')}
                  color={palette.accent}
                  selected={after.judge === 'auto'}
                  disabled={busy}
                  onPress={() => setAfter({ ...after, judge: 'auto' })}
                />
                {LOOP_JUDGES.map((j) => (
                  <Chip
                    key={j.id}
                    label={j.id === agent ? t('loop.ui.create.judgeWorking', { agent: j.label }) : j.label}
                    color={palette.accent}
                    selected={after.judge === j.id}
                    disabled={busy}
                    onPress={() => setAfter({ ...after, judge: j.id })}
                  />
                ))}
                <Chip
                  label={t('loop.ui.create.judgeOff')}
                  color={palette.accent}
                  selected={after.judge === 'off'}
                  disabled={busy}
                  onPress={() => setAfter({ ...after, judge: 'off' })}
                />
              </View>
              {canPropose ? (
                <>
                  <Text style={styles.fieldLabel}>{t('loop.ui.create.propose')}</Text>
                  <View style={styles.chips}>
                    {PROPOSE_CHOICES.map((choice) => (
                      <Chip
                        key={choice.value}
                        label={t(choice.labelKey)}
                        color={palette.accent}
                        selected={after.propose === choice.value}
                        disabled={busy}
                        onPress={() => setAfter({ ...after, propose: choice.value })}
                      />
                    ))}
                  </View>
                  {after.propose !== 'off' ? <Text style={styles.hint}>{t('loop.ui.create.proposeNote')}</Text> : null}
                </>
              ) : null}
              {after.judge !== 'off' ? <Text style={styles.hint}>{t('loop.ui.create.judgeNote')}</Text> : null}
              {canImprove && after.judge !== 'off' ? (
                <>
                  <Text style={styles.fieldLabel}>{t('loop.ui.create.rubric')}</Text>
                  <TextInput
                    testID="loop-create-rubric"
                    accessibilityLabel={t('loop.ui.create.rubric')}
                    style={styles.goalInput}
                    multiline
                    textAlignVertical="top"
                    maxLength={LOOP_RUBRIC_CHARS}
                    value={after.rubric ?? ''}
                    editable={!busy}
                    placeholder={t('loop.ui.create.rubricPlaceholder')}
                    placeholderTextColor={palette.textFaint}
                    onChangeText={(rubric) => setAfter({ ...after, rubric })}
                  />
                  <Text style={styles.hint}>{t('loop.ui.create.rubricNote')}</Text>
                </>
              ) : null}
            </View>

            {canImprove && points.length > 0 ? (
              <View style={styles.card} testID="loop-create-points">
                <View style={styles.switchRow}>
                  <Text style={styles.switchLabel}>{t('loop.ui.create.usePoints')}</Text>
                  <Switch
                    testID="loop-create-use-points"
                    accessibilityLabel={t('loop.ui.create.usePoints')}
                    value={usePoints}
                    disabled={busy}
                    trackColor={{ true: palette.accent, false: palette.track }}
                    onValueChange={setUsePoints}
                  />
                </View>
                {usePoints
                  ? points.map((point) => (
                      <Text key={point.id} style={styles.note}>
                        {sanitizeDisplayText(point.text)}
                      </Text>
                    ))
                  : null}
              </View>
            ) : null}

            <View style={styles.card}>
              <Text style={styles.sectionLabel}>{t('loop.ui.create.after')}</Text>

              <Text style={styles.fieldLabel}>{t('loop.ui.create.improveRounds')}</Text>
              <View style={styles.chips}>
                {roundChoices.map((n) => (
                  <Chip
                    key={n}
                    label={n === 0 ? t('loop.ui.create.improveOff') : t('loop.ui.create.improveRoundsOption', { n })}
                    color={palette.accent}
                    selected={after.rounds === n}
                    disabled={busy}
                    onPress={() => setAfter({ ...after, rounds: n })}
                  />
                ))}
              </View>

              {after.rounds > 0 ? (
                <>
                  <Text style={styles.fieldLabel}>{t('loop.ui.create.improve')}</Text>
                  <View style={styles.chips}>
                    {LOOP_LENSES.map((lens) => (
                      <Chip
                        key={lens}
                        label={lensWords(lens, t)}
                        color={palette.accent}
                        selected={after.lenses.includes(lens)}
                        disabled={busy}
                        onPress={() => setAfter(toggleLens(after, lens))}
                      />
                    ))}
                  </View>
                  {after.lenses.length > 0 ? <Text style={styles.hint}>{t('loop.ui.create.improveNote')}</Text> : null}
                </>
              ) : null}
            </View>

            <View style={styles.card}>
              <Text style={styles.sectionLabel}>{t('loop.ui.create.limits')}</Text>
              <View style={styles.limitsRow}>
                <View style={styles.limitCol}>
                  <Text style={styles.fieldLabel}>{t('loop.ui.create.maxIterations')}</Text>
                  <TextInput
                    testID="loop-create-max-iterations"
                    style={styles.input}
                    keyboardType="number-pad"
                    value={form.maxIterations}
                    editable={!busy}
                    onChangeText={(maxIterations) => {
                      setForm({ ...form, maxIterations });
                      setError(null);
                    }}
                  />
                </View>
                <View style={styles.limitCol}>
                  <Text style={styles.fieldLabel}>{t('loop.ui.create.maxMinutes')}</Text>
                  <TextInput
                    testID="loop-create-max-minutes"
                    style={styles.input}
                    keyboardType="number-pad"
                    value={form.maxMinutes}
                    editable={!busy}
                    onChangeText={(maxMinutes) => {
                      setForm({ ...form, maxMinutes });
                      setError(null);
                    }}
                  />
                </View>
              </View>
              <Text style={styles.hint}>{t('loop.ui.create.guardNote')}</Text>
            </View>

            {error ? <ErrorBanner message={error} /> : null}

            <View style={styles.footerActions}>
              <Button
                label={t('loop.ui.create.cancel')}
                disabled={busy}
                onPress={() => (router.canGoBack() ? router.back() : router.replace('/loops'))}
                style={styles.footerBtn}
              />
              <Button
                tone="primary"
                label={busy ? t('loop.ui.create.starting') : t('loop.ui.create.start')}
                busy={busy}
                disabled={busy || !workspaceId || draftLoading || !formReady}
                onPress={() => void start()}
                style={styles.footerBtn}
              />
            </View>
          </>
        ) : null}
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    screen: { backgroundColor: palette.background, flex: 1 },
    content: { gap: spacing.lg, padding: layout.gutter, paddingBottom: spacing.xxl * 2 },
    card: {
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: radius.card,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.md,
      padding: spacing.xl,
    },
    sectionLabel: { color: palette.textFaint, fontSize: 11.5, fontWeight: '700', letterSpacing: 0.3 },
    fieldLabel: { color: palette.textMuted, fontSize: 12.5, fontWeight: '600' },
    hint: { color: palette.textFaint, fontSize: 12, lineHeight: 17 },
    note: { color: palette.textMuted, fontSize: 13.5, lineHeight: 19 },
    loadingBox: { alignItems: 'center', flexDirection: 'row', gap: spacing.md, padding: spacing.lg },
    chips: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    listGap: { gap: spacing.sm },
    goalInput: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      color: palette.text,
      fontSize: 14,
      lineHeight: 20,
      minHeight: 96,
      padding: spacing.lg,
    },
    input: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      color: palette.text,
      fontSize: 13.5,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
    },
    monoInput: { ...monoText },
    monoLine: { ...monoText, color: palette.textMuted, fontSize: 11.5 },
    criterionRow: {
      alignItems: 'flex-start',
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.md,
      padding: spacing.md,
    },
    criterionOff: { opacity: 0.55 },
    checkbox: {
      alignItems: 'center',
      borderColor: palette.border,
      borderRadius: radius.sm,
      borderWidth: 1,
      height: 22,
      justifyContent: 'center',
      marginTop: spacing.xs,
      width: 22,
    },
    criterionBody: { flex: 1, gap: spacing.xs },
    criterionInput: { color: palette.text, fontSize: 13.5, fontWeight: '600', padding: 0 },
    removeBtn: { padding: spacing.xs },
    addBox: {
      borderTopColor: palette.border,
      borderTopWidth: StyleSheet.hairlineWidth,
      gap: spacing.sm,
      paddingTop: spacing.md,
    },
    switchRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    switchLabel: { color: palette.text, flex: 1, fontSize: 13.5 },
    limitsRow: { flexDirection: 'row', gap: spacing.md },
    limitCol: { flex: 1, gap: spacing.xs },
    actions: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.md },
    footerActions: { flexDirection: 'row', gap: spacing.md },
    footerBtn: { flex: 1 },
  });

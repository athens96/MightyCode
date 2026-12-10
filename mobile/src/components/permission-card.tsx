import { StyleSheet, Text, View } from 'react-native';
import type { MobilePermission } from '@/api/types';
import { Button, Card } from '@/components/ui';
import { VoiceDictationBar, VoiceMicButton, useVoiceDictation } from '@/components/voice-dictation';
import { detectMobileComputerUse, shouldShowMobileSafetyNote } from '@/lib/computer-use';
import { t } from '@/lib/i18n';
import { parseVoiceApprovalCommand } from '@/lib/voice-approval';
import { showToast } from '@/store/toast';
import { monoText, radius, spacing, typeScale, useStyles, type Palette } from '@/theme';

/**
 * A tool the pane wants to run, waiting for Allow or Deny. An AskUserQuestion request is
 * not drawn here: it carries a `questionnaire` and the screen docks a
 * `QuestionnaireCard` above the composer for it instead, as the Mac does.
 */
export function PermissionCard({
  permission,
  busy,
  onDecide,
}: {
  permission: MobilePermission;
  busy: boolean;
  onDecide: (allow: boolean) => void;
}) {
  const styles = useStyles(makeStyles);
  const computerUse = detectMobileComputerUse(permission);
  const safetyNote = computerUse ? t(computerUse.safetyNoteKey) : '';
  const showSafetyNote = Boolean(computerUse && shouldShowMobileSafetyNote(permission.summary, safetyNote));
  const voice = useVoiceDictation({
    disabled: busy,
    onDictated: (spoken) => {
      const decision = parseVoiceApprovalCommand(spoken);
      if (decision === 'allow') {
        if (!permission.canAllow) {
          showToast(t('permission.voice.cannotAllow'), 'error');
          return;
        }
        showToast(t('permission.voice.approved'), 'success');
        onDecide(true);
      } else if (decision === 'deny') {
        showToast(t('permission.voice.denied'), 'info');
        onDecide(false);
      } else {
        showToast(t('permission.voice.unrecognized'), 'error');
      }
    },
  });

  return (
    <Card style={styles.card}>
      <View style={styles.headerRow}>
        <Text style={styles.tool}>{permission.toolName}</Text>
        {computerUse ? (
          <View style={styles.rolePill} accessible accessibilityRole="text" accessibilityLabel={t(computerUse.roleKey)}>
            <View style={styles.roleDot} accessibilityElementsHidden importantForAccessibility="no" />
            <Text style={styles.roleText}>{t(computerUse.roleKey)}</Text>
          </View>
        ) : null}
      </View>
      <Text style={styles.title}>{permission.title}</Text>
      {permission.headline ? <Text style={styles.headline}>{permission.headline}</Text> : null}

      {permission.fields.map((field) => (
        <View key={`${field.label}:${field.value}`} style={styles.field}>
          <Text style={styles.fieldLabel}>{field.label}</Text>
          <Text style={styles.fieldValue}>{field.value}</Text>
        </View>
      ))}

      {permission.summary ? <Text style={styles.summary}>{permission.summary}</Text> : null}
      {showSafetyNote ? <Text style={styles.safetyNote}>{safetyNote}</Text> : null}

      <VoiceDictationBar
        phase={voice.phase}
        levels={voice.levels}
        partial={voice.partial}
        seconds={voice.seconds}
        permissionDenied={voice.permissionDenied}
        error={voice.error}
        onStop={voice.stop}
        onCancel={voice.cancel}
        onOpenSettings={voice.openSettings}
        onDismissPermission={voice.dismissPermission}
        onDismissError={voice.dismissError}
      />

      <View style={styles.actions}>
        <VoiceMicButton
          phase={voice.phase}
          disabled={busy}
          compact
          testID="permission-voice-mic"
          onPressIn={voice.onPressIn}
          onPressOut={voice.onPressOut}
        />
        <Button
          label={t('permission.deny')}
          tone="neutral"
          busy={busy}
          style={styles.action}
          onPress={() => onDecide(false)}
        />
        <Button
          label={t('permission.allow')}
          tone="primary"
          busy={busy}
          disabled={!permission.canAllow}
          style={styles.action}
          onPress={() => onDecide(true)}
        />
      </View>
    </Card>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    // A white card ringed in the waiting amber, the tool's name on an amber tab: the one
    // place the log asks for a decision.
    card: {
      borderColor: palette.wait,
      borderWidth: 2,
      gap: spacing.sm,
      marginVertical: spacing.sm,
    },
    headerRow: {
      flexDirection: 'row',
      alignItems: 'center',
      flexWrap: 'wrap',
      gap: spacing.xs,
    },
    tool: {
      alignSelf: 'flex-start',
      backgroundColor: palette.wait,
      borderRadius: radius.round,
      color: palette.onWait,
      fontSize: 11.5,
      fontWeight: '800',
      overflow: 'hidden',
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.xs,
    },
    rolePill: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: spacing.xs,
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderWidth: 1,
      borderRadius: radius.round,
      paddingHorizontal: spacing.sm,
      paddingVertical: spacing.xs,
    },
    roleDot: {
      width: spacing.xs,
      height: spacing.xs,
      borderRadius: radius.round,
      backgroundColor: palette.wait,
    },
    roleText: {
      color: palette.text,
      fontSize: 11.5,
      fontWeight: '600',
    },
    safetyNote: {
      color: palette.textMuted,
      fontSize: 12,
      lineHeight: 17,
    },
    title: { ...typeScale.heading, color: palette.text },
    headline: { color: palette.textMuted, fontSize: 14, lineHeight: 20 },
    field: { gap: spacing.xs },
    fieldLabel: { color: palette.textFaint, fontSize: 12 },
    fieldValue: {
      ...monoText,
      backgroundColor: palette.surfaceRaised,
      borderRadius: radius.sm,
      color: palette.text,
      overflow: 'hidden',
      paddingHorizontal: spacing.sm,
      paddingVertical: spacing.xs,
    },
    summary: { color: palette.textMuted, fontSize: 14, lineHeight: 20 },
    actions: { alignItems: 'center', flexDirection: 'row', gap: spacing.sm, marginTop: spacing.xs },
    action: { flex: 1 },
  });

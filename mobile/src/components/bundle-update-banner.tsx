import { useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';
import * as Updates from 'expo-updates';
import { Button } from '@/components/ui';
import { bundleUpdateText } from '@/lib/bundle-update';
import { t } from '@/lib/i18n';
import { showToast } from '@/store/toast';
import { radius, spacing, useStyles, type Palette } from '@/theme';

/**
 * A downloaded bundle for this phone app is waiting: it is used from the next launch, or now
 * with "Restart". Nothing shows when updates are off (development builds, Expo Go) or none waits.
 */
export function BundleUpdateBanner() {
  const styles = useStyles(makeStyles);
  const { isUpdatePending, downloadedUpdate } = Updates.useUpdates();
  const [busy, setBusy] = useState(false);
  if (!Updates.isEnabled || !isUpdatePending) return null;
  const text = bundleUpdateText(downloadedUpdate?.manifest);

  const restart = async () => {
    setBusy(true);
    try {
      await Updates.reloadAsync();
    } catch (error) {
      setBusy(false);
      showToast(error instanceof Error ? error.message : String(error), 'error');
    }
  };

  return (
    <View style={styles.banner} testID="phone-bundle-update">
      <Text style={styles.text}>{t(text.key, text.params)}</Text>
      <Button
        label={t('phone.bundleUpdate.restart')}
        compact
        busy={busy}
        onPress={() => void restart()}
      />
    </View>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    banner: {
      alignItems: 'center',
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.md,
      marginBottom: spacing.md,
      padding: spacing.md,
    },
    text: { color: palette.text, flex: 1, fontSize: 13, fontWeight: '600', lineHeight: 18 },
  });

import { useCallback } from 'react';
import { StyleSheet, View } from 'react-native';
import { useFocusEffect, useLocalSearchParams } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { EmptyState } from '@/components/ui';
import { WebApprovalCard } from '@/components/web-approval';
import { t } from '@/lib/i18n';
import { refreshWebApprovals, useWebApprovalsStore } from '@/store/web-approvals';
import { layout, spacing, useStyles, type Palette } from '@/theme';

/** MC-393: the card of the browser waiting on this host, opened by its push or the alerts tab; it says so when none waits any more. */
export default function WebApprovalScreen() {
  const styles = useStyles(makeStyles);
  const insets = useSafeAreaInsets();
  const { hostId } = useLocalSearchParams<{ hostId: string }>();
  const browser = useWebApprovalsStore((store) => store.waiting[hostId]);
  const show = useWebApprovalsStore((store) => store.show);
  useFocusEffect(
    useCallback(() => {
      show(hostId);
      refreshWebApprovals(hostId);
      return () => show(undefined);
    }, [hostId, show]),
  );
  return (
    <View style={[styles.screen, { paddingBottom: insets.bottom + spacing.md }]}>
      {browser ? (
        <WebApprovalCard key={browser.id} hostId={hostId} browser={browser} />
      ) : (
        <EmptyState icon="alerts" title={t('phone.webApproval.none')} description={t('phone.webApproval.noneBody')} />
      )}
    </View>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    screen: { backgroundColor: palette.background, flex: 1, paddingHorizontal: layout.gutter, paddingTop: spacing.md },
  });

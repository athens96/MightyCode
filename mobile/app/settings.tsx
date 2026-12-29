import { useEffect, useState, useSyncExternalStore } from 'react';
import { AppState, Linking, PermissionsAndroid, Platform, ScrollView, StyleSheet } from 'react-native';
import { router } from 'expo-router';
import Constants from 'expo-constants';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { SettingRow, SettingSwitch, SettingsSection } from '@/components/settings-rows';
import { PickerSheet } from '@/components/sheets';
import { glanceSettings } from '@/lib/glance/settings';
import { WIDGET_LAYOUTS, widgetLayout, type WidgetLayout } from '@/lib/glance/widget-layout';
import { t } from '@/lib/i18n';
import { showToast } from '@/store/toast';
import { isLiveActivitySupported } from '@/lib/push/live-activity';
import { supportsPromotedLiveUpdates } from '@/lib/push/live-progress-native';
import { LIVE_CARD_LAYOUTS, liveProgressSettings, type LiveCardLayout } from '@/lib/push/live-progress-settings';
import { PUSH_KINDS, type PushKind } from '@/lib/push/message';
import { chooseLiveCardLayout, clearAllLiveProgress } from '@/lib/push/runtime';
import { pushSettings } from '@/lib/push/settings';
import { stopMobileReadAloud } from '@/lib/read-aloud';
import { tabSettings } from '@/lib/tab-settings';
import { mobileVoiceSettings } from '@/lib/voice-settings';
import { layout, spacing, useStyles, type Palette } from '@/theme';

/** MC-475: the home widget's layouts, in the order the picker lists them. */
const LAYOUT_LABEL: Record<WidgetLayout, string> = {
  progress: 'glanceMobile.layoutProgress',
  limits: 'glanceMobile.layoutLimits',
  rings: 'glanceMobile.layoutRings',
  tasks: 'glanceMobile.layoutTasks',
};

/** MC-569: a notification for each task, or one board for all of them. */
const LIVE_LAYOUT_LABEL: Record<LiveCardLayout, string> = {
  cards: 'phone.settings.liveLayoutCards',
  board: 'phone.settings.liveLayoutBoard',
};

const KIND_LABEL: Record<PushKind, string> = {
  completed: 'phone.settings.kind.completed',
  failed: 'phone.settings.kind.failed',
  permission: 'phone.settings.kind.permission',
  question: 'phone.settings.kind.question',
  plan: 'phone.settings.kind.plan',
  signin: 'phone.settings.kind.signin',
  budget: 'phone.settings.kind.budget',
};

/** Whether Android lets this app post notifications (Android 13 and later ask for it). */
async function notificationsAllowed(): Promise<boolean> {
  if (Platform.OS !== 'android' || Number(Platform.Version) < 33) return true;
  return PermissionsAndroid.check(PermissionsAndroid.PERMISSIONS.POST_NOTIFICATIONS);
}

/** Android 16 and later can show the live card in the status bar and on the lock screen (a Live Update), when allowed. */
function liveUpdatesBlocked(): boolean {
  return Platform.OS === 'android' && Number(Platform.Version) >= 36 && !supportsPromotedLiveUpdates();
}

/** Opens Android's Live Update setting for this app (MC-312), else the app's settings page. */
function openLiveUpdateSettings(): void {
  const pkg = Constants.expoConfig?.android?.package;
  const extras = pkg ? [{ key: 'android.provider.extra.APP_PACKAGE', value: pkg }] : [];
  Linking.sendIntent('android.settings.MANAGE_APP_PROMOTED_NOTIFICATIONS', extras).catch(() => {
    void Linking.openSettings();
  });
}

/** Which notifications the paired hosts send, whether the beta 봇 tab shows, whether crash reports go out, and the app's version. */
export default function SettingsScreen() {
  const styles = useStyles(makeStyles);
  const insets = useSafeAreaInsets();
  const settings = useSyncExternalStore(pushSettings.subscribe, pushSettings.get);
  const liveProgress = useSyncExternalStore(liveProgressSettings.subscribe, liveProgressSettings.get);
  const showNames = useSyncExternalStore(glanceSettings.subscribe, glanceSettings.get);
  const layoutChoice = useSyncExternalStore(widgetLayout.subscribe, widgetLayout.get);
  const [layoutPicker, setLayoutPicker] = useState(false);
  const [cardPicker, setCardPicker] = useState(false);
  const tabs = useSyncExternalStore(tabSettings.subscribe, tabSettings.get);
  const voice = useSyncExternalStore(mobileVoiceSettings.subscribe, mobileVoiceSettings.get);
  const [allowed, setAllowed] = useState(true);
  // An iPhone shows the live card as a Live Activity, when the user allows them for the app (MC-286).
  const [liveActivities, setLiveActivities] = useState(() => isLiveActivitySupported());
  const [liveUpdatesOff, setLiveUpdatesOff] = useState(() => liveUpdatesBlocked());
  const version = Constants.expoConfig?.version;

  // The user may turn notifications on in the phone's settings and come back.
  useEffect(() => {
    const check = () => {
      notificationsAllowed().then(setAllowed).catch(() => undefined);
      setLiveActivities(isLiveActivitySupported());
      setLiveUpdatesOff(liveUpdatesBlocked());
    };
    check();
    const subscription = AppState.addEventListener('change', (state) => {
      if (state === 'active') check();
    });
    return () => subscription.remove();
  }, []);

  // Each change is built on the store's latest value, so two quick toggles both stay.
  const setKind = (kind: PushKind, value: boolean) => {
    void pushSettings.update((now) => ({ ...now, kinds: { ...now.kinds, [kind]: value } }));
  };
  const setLiveProgress = (value: boolean) => {
    if (!value) clearAllLiveProgress();
    void liveProgressSettings.setEnabled(value);
  };
  const setCrashReports = (value: boolean) => {
    void pushSettings.update((now) => ({ ...now, crashReports: value }));
  };

  return (
    <ScrollView
      contentContainerStyle={[styles.page, { paddingBottom: insets.bottom + spacing.xl }]}
    >
      <SettingsSection
        title={t('phone.settings.notifications')}
        footnote={t('phone.settings.notificationsHint')}
      >
        {!allowed ? (
          <SettingRow
            label={t('phone.settings.openSystem')}
            caption={t('phone.settings.permissionOff')}
            warning
            onPress={() => void Linking.openSettings()}
          />
        ) : null}
        {Platform.OS === 'android' ? (
          <SettingSwitch
            label={t('phone.settings.liveProgress')}
            caption={t('phone.settings.liveProgressHint')}
            value={liveProgress.enabled}
            onChange={setLiveProgress}
          />
        ) : null}
        {Platform.OS === 'android' && liveProgress.enabled && liveUpdatesOff ? (
          <SettingRow
            label={t('phone.settings.liveUpdatesOff')}
            caption={t('phone.settings.liveUpdatesOffHint')}
            warning
            onPress={openLiveUpdateSettings}
          />
        ) : null}
        {Platform.OS === 'ios' && liveActivities ? (
          <SettingSwitch
            label={t('phone.settings.liveProgress')}
            caption={t('phone.settings.liveProgressHintIos')}
            value={liveProgress.enabled}
            onChange={setLiveProgress}
          />
        ) : null}
        {liveProgress.enabled && (Platform.OS === 'android' || (Platform.OS === 'ios' && liveActivities)) ? (
          <SettingRow
            label={t('phone.settings.liveLayout')}
            value={t(LIVE_LAYOUT_LABEL[liveProgress.layout])}
            onPress={() => setCardPicker(true)}
          />
        ) : null}
        {PUSH_KINDS.map((kind) => (
          <SettingSwitch
            key={kind}
            label={t(KIND_LABEL[kind])}
            value={settings.kinds[kind]}
            onChange={(value) => setKind(kind, value)}
          />
        ))}
      </SettingsSection>
      <PickerSheet
        visible={cardPicker}
        title={t('phone.settings.liveLayout')}
        note={t('phone.settings.liveLayoutHint')}
        options={LIVE_CARD_LAYOUTS.map((id) => ({ id, label: t(LIVE_LAYOUT_LABEL[id]) }))}
        selectedId={liveProgress.layout}
        busy={false}
        locked={false}
        onSelect={(id) => {
          void chooseLiveCardLayout(id as LiveCardLayout).catch(() => showToast(t('glanceMobile.saveError'), 'error'));
        }}
        onClose={() => setCardPicker(false)}
      />
      <SettingsSection title={t('glanceMobile.widget')} footnote={t('glanceMobile.widgetHint')}>
        <SettingRow label={t('glanceMobile.title')} onPress={() => router.push('/glance')} />
        {widgetLayout.supported ? (
          <SettingRow
            label={t('glanceMobile.layout')}
            value={t(LAYOUT_LABEL[layoutChoice])}
            onPress={() => setLayoutPicker(true)}
          />
        ) : null}
        <SettingSwitch
          label={t('glanceMobile.showNames')}
          caption={t('glanceMobile.namesHint')}
          value={showNames}
          onChange={(value) => {
            void glanceSettings.setShowNames(value).catch(() => showToast(t('glanceMobile.saveError'), 'error'));
          }}
        />
      </SettingsSection>
      <PickerSheet
        visible={layoutPicker}
        title={t('glanceMobile.layout')}
        note={t('glanceMobile.layoutHint')}
        options={WIDGET_LAYOUTS.map((id) => ({ id, label: t(LAYOUT_LABEL[id]) }))}
        selectedId={layoutChoice}
        busy={false}
        locked={false}
        onSelect={(id) => {
          void widgetLayout.set(id as WidgetLayout).catch(() => showToast(t('glanceMobile.saveError'), 'error'));
        }}
        onClose={() => setLayoutPicker(false)}
      />
      <SettingsSection title={t('phone.settings.tabs')}>
        <SettingSwitch
          label={t('phone.settings.showBots')}
          caption={t('phone.settings.showBotsHint')}
          value={tabs.showBots}
          onChange={(value) => void tabSettings.setShowBots(value)}
        />
      </SettingsSection>
      <SettingsSection title={t('settings.voice.sectionTitle')}>
        <SettingSwitch
          label={t('settings.voice.readAloudToggle')}
          caption={t('settings.voice.readAloudDescription')}
          value={voice.readAloud}
          onChange={(value) => {
            if (!value) stopMobileReadAloud();
            void mobileVoiceSettings.setReadAloud(value);
          }}
        />
      </SettingsSection>
      <SettingsSection title={t('settings.appInfo.sectionTitle')}>
        <SettingSwitch
          label={t('phone.settings.crashReports')}
          caption={t('phone.settings.crashReportsHint')}
          value={settings.crashReports}
          onChange={setCrashReports}
        />
        {version ? <SettingRow label={t('settings.appInfo.versionLabel')} value={version} /> : null}
      </SettingsSection>
    </ScrollView>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    page: {
      backgroundColor: palette.background,
      flexGrow: 1,
      gap: spacing.xxl,
      paddingHorizontal: layout.gutter,
      paddingTop: spacing.xl,
    },
  });

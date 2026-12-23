import { useCallback, useEffect, useRef, useState } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import { ApiError, describeError } from '@/api/client';
import type { WebApprovalVerb } from '@/api/types';
import { BottomSheet } from '@/components/sheets';
import { StatusDot } from '@/components/status-dot';
import { Button } from '@/components/ui';
import { useCapabilities } from '@/hooks/use-capabilities';
import { useNow } from '@/hooks/use-now';
import { hasCapability } from '@/lib/capabilities';
import { t } from '@/lib/i18n';
import { useHostsStore } from '@/store/hosts';
import { useHostClient, useLiveStore } from '@/store/live';
import { showToast } from '@/store/toast';
import {
  parseWaiting,
  refreshWebApprovals,
  registerWebApprovalsRefresh,
  useWebApprovalsStore,
  type WaitingBrowser,
} from '@/store/web-approvals';
import { radius, spacing, useStyles, type Palette } from '@/theme';

/** How long the pictures are on screen before 허용 works, so a tap meant for something else cannot allow a browser. */
export const PICTURES_FIRST_MS = 1_000;

/**
 * MC-393: keeps the browser waiting on one host in the store. The host says when to look (`notify` with the scope
 * `webApprovals`, or `/m1/state`'s `webApprovalsRevision` where a list is already polled); a tunnel that came back looks once.
 * No timer asks the host.
 */
function WebApprovalWatch({ hostId }: { hostId: string }) {
  const client = useHostClient(hostId);
  const supported = hasCapability(useCapabilities(hostId, client), 'webApproval');
  const revision = useLiveStore((store) => store.states[hostId]?.webApprovalsRevision);
  const set = useWebApprovalsStore((store) => store.set);
  const drop = useWebApprovalsStore((store) => store.drop);
  const waiting = useWebApprovalsStore((store) => store.waiting[hostId]);
  const inflight = useRef<AbortController | null>(null);

  const read = useCallback(() => {
    inflight.current?.abort();
    if (!client || !supported) return;
    const controller = new AbortController();
    inflight.current = controller;
    client
      .webApprovals(controller.signal)
      .then((raw) => {
        if (!controller.signal.aborted) set(hostId, parseWaiting(raw, Date.now()));
      })
      .catch((error: unknown) => {
        // The web was switched off (404); a lost tunnel reads again when it is back.
        if (!controller.signal.aborted && error instanceof ApiError && error.status === 404) set(hostId, undefined);
      });
  }, [client, hostId, set, supported]);

  useEffect(() => {
    read();
  }, [read, revision]);
  useEffect(() => {
    if (!client || !supported) return undefined;
    const stopNotify = client.onNotify((event) => {
      if (event.scope === 'webApprovals') read();
    });
    const stopState = client.onStateChange((state) => {
      if (state === 'ready') read();
    });
    return () => {
      stopNotify();
      stopState();
    };
  }, [client, read, supported]);
  useEffect(() => registerWebApprovalsRefresh(hostId, read), [hostId, read]);
  useEffect(() => () => inflight.current?.abort(), []);

  // The host's own 60 seconds end the card even when the tunnel is down.
  useEffect(() => {
    if (!waiting) return undefined;
    const timer = setTimeout(() => drop(hostId, waiting.id), Math.max(0, waiting.until - Date.now()));
    return () => clearTimeout(timer);
  }, [drop, hostId, waiting]);
  return null;
}

/** Watches every paired host and opens the card over whatever screen is on, once per browser. */
export function WebApprovalRoot() {
  const hosts = useHostsStore((store) => store.hosts);
  const { waiting, closed, screen, close } = useWebApprovalsStore();
  const host = hosts.find(({ id }) => id !== screen && waiting[id] && closed[id] !== waiting[id].id);
  const browser = host && waiting[host.id];
  return (
    <>
      {hosts.map(({ id }) => (
        <WebApprovalWatch key={id} hostId={id} />
      ))}
      {host && browser ? (
        // Closing the sheet answers nothing: the computer still waits, and the alerts tab keeps the row.
        <BottomSheet
          visible
          scroll={false}
          title={t('phone.webApproval.title')}
          onClose={() => close(host.id, browser.id)}
        >
          <WebApprovalCard key={browser.id} hostId={host.id} browser={browser} />
        </BottomSheet>
      ) : null}
    </>
  );
}

/**
 * The browser asking: its pictures first, then the name it gave itself and what it would get. The pictures and the buttons stay
 * on screen while the rest scrolls, and 허용 works only once the pictures have been there for a moment.
 */
export function WebApprovalCard({ hostId, browser }: { hostId: string; browser: WaitingBrowser }) {
  const styles = useStyles(makeStyles);
  const client = useHostClient(hostId);
  const drop = useWebApprovalsStore((store) => store.drop);
  const [busy, setBusy] = useState<WebApprovalVerb | null>(null);
  const [laidOut, setLaidOut] = useState(false);
  const [compared, setCompared] = useState(false);
  const answering = useRef(false);
  const now = useNow(1_000);
  const seconds = Math.max(0, Math.ceil((browser.until - now) / 1_000));

  useEffect(() => {
    if (!laidOut) return undefined;
    const timer = setTimeout(() => setCompared(true), PICTURES_FIRST_MS);
    return () => clearTimeout(timer);
  }, [laidOut]);

  const answer = (verb: WebApprovalVerb) => {
    if (!client || answering.current) return;
    answering.current = true;
    setBusy(verb);
    client
      .answerWebApproval(browser.id, verb)
      .then(() => {
        drop(hostId, browser.id);
        showToast(t(verb === 'allow' ? 'phone.webApproval.allowed' : 'phone.webApproval.refused'), 'success');
      })
      .catch((error: unknown) => {
        // Answered on the computer first, out of time, or the browser left: this answer changed nothing.
        const late = error instanceof ApiError && (error.status === 404 || error.status === 409);
        if (late) drop(hostId, browser.id);
        showToast(late ? t('phone.webApproval.late') : describeError(error), late ? 'info' : 'error');
      })
      .finally(() => {
        answering.current = false;
        setBusy(null);
        refreshWebApprovals(hostId);
      });
  };

  const access = [
    browser.access.read && t('settings.web.read'),
    browser.access.execute && t('settings.web.execute'),
    browser.access.respond && t('settings.web.respond'),
    browser.access.settings && t('settings.web.paneSettings'),
  ].filter((line): line is string => typeof line === 'string');
  const shared = [
    ...browser.workspaces.map(({ name, path }) => (path ? `${name} · ${path}` : name)),
    ...browser.bots.map((handle) => `@${handle}`),
  ];
  const none = [t('settings.web.empty')];
  return (
    <View style={styles.card} testID="web-approval">
      <View
        accessible
        accessibilityRole="image"
        accessibilityLabel={t('settings.web.approvePictures', { pictures: browser.pictures.join(' ') })}
        onLayout={() => setLaidOut(true)}
        style={styles.pictures}
        testID="web-approval-pictures"
      >
        {browser.pictures.map((picture, index) => (
          // Two of the six may be the same picture.
          <Text key={index} maxFontSizeMultiplier={1.2} style={styles.picture}>
            {picture}
          </Text>
        ))}
      </View>
      <ScrollView style={styles.rest} contentContainerStyle={styles.lines}>
        <Text style={styles.strong}>{t('settings.web.approvePicturesHint')}</Text>
        <Text style={styles.text}>{t('settings.web.approve', { computer: browser.computer })}</Text>
        <Text style={styles.text}>{t('settings.web.approveName', { name: browser.name })}</Text>
        <Text style={styles.label}>{t('phone.webApproval.access')}</Text>
        {(access.length ? access : none).map((line) => (
          <Text key={line} style={styles.text}>
            {line}
          </Text>
        ))}
        <Text style={styles.label}>{t('phone.webApproval.shared')}</Text>
        {(shared.length ? shared : none).map((line, index) => (
          <Text key={index} style={styles.text}>
            {line}
          </Text>
        ))}
      </ScrollView>
      <Text style={styles.left}>{t('phone.webApproval.seconds', { count: seconds })}</Text>
      <View style={styles.actions}>
        <Button
          label={t('settings.mobileRemote.approval.refuse')}
          busy={busy === 'deny'}
          disabled={!client || busy !== null}
          onPress={() => answer('deny')}
          style={styles.action}
        />
        <Button
          tone="primary"
          label={t('settings.mobileRemote.approval.allow')}
          busy={busy === 'allow'}
          disabled={!client || busy !== null || !compared || seconds === 0}
          onPress={() => answer('allow')}
          style={styles.action}
        />
      </View>
    </View>
  );
}

/** The alerts tab's row for a browser still waiting; it opens the card and answers nothing itself. */
export function WebApprovalRow({ hostId }: { hostId: string }) {
  const styles = useStyles(makeStyles);
  const browser = useWebApprovalsStore((store) => store.waiting[hostId]);
  if (!browser) return null;
  return (
    <View style={styles.row} testID="web-approval-row">
      <StatusDot tone="wait" />
      <View style={styles.rowText}>
        <Text style={styles.strong}>{t('phone.webApproval.title')}</Text>
        <Text numberOfLines={1} style={styles.left}>
          {browser.computer}
        </Text>
      </View>
      <Button
        compact
        label={t('phone.webApproval.review')}
        onPress={() => router.push(`/host/${encodeURIComponent(hostId)}/web-approval` as never)}
      />
    </View>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    card: { flexShrink: 1, gap: spacing.md, paddingBottom: spacing.lg },
    pictures: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      justifyContent: 'space-around',
      paddingVertical: spacing.md,
    },
    picture: { fontSize: 32, lineHeight: 42 },
    rest: { flexGrow: 0, flexShrink: 1 },
    lines: { gap: spacing.sm },
    strong: { color: palette.text, fontSize: 15, fontWeight: '600', lineHeight: 21 },
    text: { color: palette.text, fontSize: 14, lineHeight: 20 },
    label: { color: palette.textMuted, fontSize: 12.5, fontWeight: '700', lineHeight: 17, marginTop: spacing.xs },
    left: { color: palette.textMuted, fontSize: 12.5, lineHeight: 17 },
    actions: { flexDirection: 'row', gap: spacing.md },
    action: { flex: 1 },
    row: {
      alignItems: 'center',
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: radius.card,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.md,
      marginBottom: spacing.sm,
      padding: spacing.md,
    },
    rowText: { flex: 1, minWidth: 0 },
  });

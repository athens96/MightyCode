import { useCallback, useRef, useState } from 'react';
import { Platform, ScrollView, Text, TextInput } from 'react-native';
import { router, useFocusEffect } from 'expo-router';
import { BotsPoller } from '@/components/bots-poller';
import { Button, ErrorBanner } from '@/components/ui';
import { useBotsStore } from '@/store/bots';
import { useHostClient } from '@/store/live';
import { useHostsStore } from '@/store/hosts';
import { showToast } from '@/store/toast';
import { usePalette, spacing } from '@/theme';
import { describeError } from '@/api/client';
import { t } from '@/lib/i18n';
import { shareToBot } from '@/lib/share-to-bot';
import { acceptFiles, formatBytes, type PickedFile } from '@/lib/uploads';
import { fileNameOf, fileSizeOf, readFileSlice } from '@/lib/file-slices';

type Target = { host: string; pane: string };
type Sharing = typeof import('expo-sharing');

// Android redirects ACTION_SEND to mightycode://expo-sharing. Read text without resolving URLs.
export default function ShareToBot() {
  const palette = usePalette();
  const hosts = useHostsStore(s => s.hosts);
  const states = useBotsStore(s => s.hosts);
  const [target, setTarget] = useState<Target>();
  const [text, setText] = useState('');
  const [files, setFiles] = useState<PickedFile[]>([]);
  const [error, setError] = useState('');
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  const sharing = useRef<Sharing | null>(null);
  const client = useHostClient(target?.host);
  const bot = target && states[target.host]?.data?.bots.find(b => b.id === target.pane);
  const generation = useRef(0);
  useFocusEffect(useCallback(() => {
    const token = ++generation.current;
    setReady(false);
    setTarget(undefined);
    setFiles([]);
    setText('');
    setError('');
    async function read() {
      if (Platform.OS !== 'android') throw new Error(t('files.preview.failed'));
      const source: Sharing = require('expo-sharing');
      sharing.current = source;
      const raw = source.getSharedPayloads();
      if (!raw.length) throw new Error(t('files.preview.failed'));
      if (raw.every(p => p.shareType === 'url' || p.shareType === 'text')) {
        setText(raw.map(p => p.value).join('\n'));
      } else {
        if (raw.some(p => !p.value.startsWith('content://') || !(p.mimeType?.startsWith('image/') || p.mimeType === 'application/pdf'))) {
          throw new Error(t('files.preview.failed'));
        }
        const payloads = await source.getResolvedSharedPayloadsAsync();
        if (token !== generation.current) return;
        const picked = payloads.map(p => {
          if (!('contentUri' in p) || !p.contentUri?.startsWith('file:')) throw new Error(t('files.preview.failed'));
          const uri = p.contentUri;
          return { uri, name: fileNameOf(uri, 'attachment'), size: fileSizeOf(uri), mimeType: p.mimeType };
        });
        const checked = acceptFiles([], picked);
        if (checked.error || checked.files.length !== raw.length) throw new Error(checked.error ?? t('files.preview.failed'));
        setFiles(checked.files);
      }
      setReady(true);
    }
    void read().catch(e => { if (token === generation.current) setError(describeError(e)); });
    return () => { generation.current++; };
  }, []));
  const close = () => {
    sharing.current?.clearSharedPayloads();
    router.replace('/bots');
  };
  const send = async () => {
    if (!ready || !client || !bot || busy || bot.asleep || bot.state === 'needsYou') return;
    setBusy(true);
    setError('');
    const token = generation.current;
    try {
      const sent = await shareToBot(client, bot.id, text, files, readFileSlice, () => token !== generation.current);
      if (!sent || token !== generation.current) return;
      showToast(t('botHome.started', { handle: bot.handle }), 'success');
      close();
    } catch (e) { if (token === generation.current) setError(describeError(e)); }
    finally { setBusy(false); }
  };
  return <ScrollView keyboardShouldPersistTaps="handled" style={{ backgroundColor: palette.background }}
    contentContainerStyle={{ padding: spacing.lg, gap: spacing.md }}>
    {error ? <ErrorBanner message={error} /> : null}
    {files.map(file => <Text key={file.uri} style={{ color: palette.text }}>{file.name} · {formatBytes(file.size)}</Text>)}
    <TextInput multiline editable={ready && !busy} placeholder={t('bot.quick.placeholder')} value={text} onChangeText={setText}
      placeholderTextColor={palette.textMuted} style={{ minHeight: 84, color: palette.text }} />
    {!hosts.length && <Text style={{ color: palette.text }}>{t('phone.hosts.empty.title')}</Text>}
    {hosts.map(host => <BotsPoller key={host.id} hostId={host.id} />)}
    {hosts.flatMap(host => (states[host.id]?.data?.bots ?? []).map(b => (
      <Button key={JSON.stringify([host.id, b.id])} tone={target?.host === host.id && target.pane === b.id ? 'primary' : 'neutral'}
        label={host.name + ' · @' + b.handle} disabled={busy || b.asleep || b.state === 'needsYou'}
        onPress={() => setTarget({ host: host.id, pane: b.id })} />
    )))}
    <Button label={t('phone.composer.send')} busy={busy} disabled={!ready || !client || !bot || bot.asleep || bot.state === 'needsYou' || (!files.length && !text.trim())} onPress={() => void send()} />
    <Button label={t('common.cancel')} tone="neutral" disabled={busy} onPress={close} />
  </ScrollView>;
}

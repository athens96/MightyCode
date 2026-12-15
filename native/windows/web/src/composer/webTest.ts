import { useCallback, useEffect, useRef, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { usePaneShown } from '../pane/shown';

const secret = /^(?:token|access_token|refresh_token|id_token|password|api_key|apikey|authorization|key|secret|session)$/i;

// Match the literal authority before URL normalizes alternate IPv4 spellings or discards empty credentials.
// The host checks the workspace's current run actions and assigned port block again at submission.
export function validWebTestUrl(address: string): boolean {
  if (address.length > 2048 || /[\s\\\p{Cc}\p{Cf}]/u.test(address)
      || !/^https?:\/\/(?:localhost|127\.0\.0\.1|\[::1\])(?::\d+)?(?:[/?#]|$)/i.test(address)) return false;
  try {
    const url = new URL(address);
    const hash = url.hash.slice(1);
    const params = new URLSearchParams(hash.slice(hash.indexOf('?') + 1));
    return url.port !== '0' && ![...url.searchParams.keys(), ...params.keys()].some(key => secret.test(key));
  } catch { return false; }
}

interface WebTestStatus {
  state: 'ready' | 'node' | 'playwright' | 'browser' | 'unavailable';
  url?: string;
}

export function useWebTest(target: { paneId: string } | null, mac: boolean) {
  const { bridge, t } = useServices();
  const shown = usePaneShown();
  const settingsOpen = useStoreSelector(state => state.natives.some(n => n.id === 'settings'), Object.is, !shown || !target);
  const source = shown && !settingsOpen ? target : null;
  const [probe, setProbe] = useState<{ source: typeof source; status: WebTestStatus } | null>(null);
  const latest = useRef(0);
  const check = useCallback(async (openComponents = false) => {
    const id = ++latest.current;
    setProbe(null);
    if (!source) return;
    try {
      if (openComponents) {
        await bridge.call('openSettings', { category: 'tools' });
        if (id !== latest.current) return;
      }
      const status = await bridge.call<WebTestStatus>('webTestStatus', { paneId: source.paneId });
      if (id === latest.current) setProbe({ source, status });
    } catch {
      if (id === latest.current) setProbe({ source, status: { state: 'unavailable' } });
    }
  }, [bridge, source]);
  useEffect(() => {
    void check();
    return () => { ++latest.current; };
  }, [check]);

  // A delayed reply belongs only to the chat and selection that requested it.
  const current = probe?.source === source ? probe : null;
  const status = current?.status;
  const issue = !source || status?.state === 'ready' ? null
    : !current ? t('computerUse.chat.testChecking')
    : status?.state === 'node' ? t('computerUse.chat.testNode')
    : status?.state === 'playwright' ? t('computerUse.chat.testPlaywright')
    : status?.state === 'browser' ? t(mac ? 'computerUse.chat.testBrowserMac' : 'computerUse.chat.testBrowserWindows')
    : t('computerUse.chat.testUnavailable');
  return {
    issue, check, checked: !!current, ready: status?.state === 'ready',
    settings: !!current && status?.state !== 'ready' && (mac || status?.state !== 'browser'),
    url: status?.url && validWebTestUrl(status.url) ? status.url : '',
  };
}

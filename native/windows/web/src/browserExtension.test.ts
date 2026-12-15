// MC-416: the browser extension's sharing logic (browser-extension/share.js), checked without a browser.
import { describe, expect, it } from 'vitest';
import manifestSource from '../../../../browser-extension/manifest.json?raw';
import shareSource from '../../../../browser-extension/share.js?raw';

type Outcome = { tone: 'ok' | 'error'; key: string; detail: string };
type Share = {
  HOST: string;
  MAX_TEXT_CHARS: number;
  shareable(url: string): boolean;
  site(url: string): string;
  message(page: Record<string, unknown>): Record<string, unknown>;
  outcome(response: unknown, lastError?: string): Outcome;
};

const share = new Function(`${shareSource}\nreturn MightyShare;`)() as Share;

describe('browser extension sharing', () => {
  it('shares ordinary web pages only', () => {
    expect(share.shareable('https://example.org/a?b=1')).toBe(true);
    expect(share.shareable('http://localhost:3000/')).toBe(true);
    for (const url of ['chrome://settings', 'file:///etc/passwd', 'chrome-extension://abc/popup.html', 'about:blank', 'data:text/html,x', '', 'not a url']) {
      expect(share.shareable(url)).toBe(false);
    }
  });

  it('names the site a tab is on', () => {
    expect(share.site('https://docs.example.org:8443/path')).toBe('docs.example.org:8443');
    expect(share.site('nonsense')).toBe('');
  });

  it('sends one share message with only the page fields', () => {
    const sent = share.message({ title: 'x'.repeat(2000), url: 'https://example.org/', text: 'body', truncated: 1, cookie: 'secret' });
    expect(Object.keys(sent)).toEqual(['type', 'title', 'url', 'text', 'truncated']);
    expect(sent.type).toBe('share');
    expect((sent.title as string).length).toBe(1000);
    expect(sent.truncated).toBe(true);
    expect(share.message({})).toEqual({ type: 'share', title: '', url: '', text: '', truncated: false });
  });

  it('turns the host answer into what the popup says', () => {
    expect(share.outcome({ ok: true, id: 't-1', origin: 'https://example.org' })).toEqual({ tone: 'ok', key: 'shared', detail: 'https://example.org' });
    expect(share.outcome({ ok: false, error: 'not_running', message: 'x' }).key).toBe('errorNotRunning');
    expect(share.outcome({ ok: false, error: 'refused', message: 'only web pages' })).toEqual({ tone: 'error', key: 'errorRefused', detail: 'only web pages' });
    expect(share.outcome({ ok: false, error: 'failed', message: 'boom' }).key).toBe('errorHost');
    expect(share.outcome(undefined).key).toBe('errorHost');
    expect(share.outcome(undefined, 'Specified native messaging host not found.').key).toBe('errorNoHost');
    expect(share.outcome(undefined, 'Access to the specified native messaging host is forbidden.').key).toBe('errorNoHost');
    expect(share.outcome(undefined, 'Native host has exited.').key).toBe('errorHost');
  });

  it('asks for no more than it needs', () => {
    const manifest = JSON.parse(manifestSource) as { permissions: string[]; incognito: string; host_permissions?: unknown };
    expect(manifest.permissions).toEqual(['activeTab', 'scripting', 'nativeMessaging']);
    expect(manifest.host_permissions).toBeUndefined();
    expect(manifest.incognito).toBe('not_allowed');
    expect(share.HOST).toBe('dev.mightycode.browser');
  });
});

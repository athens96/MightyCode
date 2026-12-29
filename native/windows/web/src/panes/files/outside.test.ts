// @vitest-environment jsdom
// MC-571: the second click of a double click opens nothing, and says what the first one came to.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../../app/context';
import { translator } from '../../i18n/locale';
import { Store } from '../../store/store';
import { FilesView } from './FilesView';

const row = { path: 'blob.bin', name: 'blob.bin', depth: 0, dir: false, expanded: false, noise: false, symlink: false, symbol: 'unsupported' };
const model = { available: true, filter: '', filtering: false, rows: [row], notes: [] };
const preview = { path: 'blob.bin', name: 'blob.bin', kind: 'unsupported', external: true, banners: [], size: '1 KB', modified: '' };

describe('a second click on a file that opens outside', () => {
  beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true); });
  afterEach(() => vi.unstubAllGlobals());

  const clicks = async (opens: Promise<boolean> | boolean, between: () => void) => {
    const call = vi.fn(async (method: string) => {
      if (method === 'filesState' || method === 'filesSelect') return model;
      if (method === 'filesPreview') return preview;
      return method === 'filesOpen' ? opens : null;
    });
    const services = { bridge: { call }, store: new Store(), t: translator([en]) } as unknown as AppServices;
    const session = { id: 'p1', workspaceId: 'w1', kind: 'files', title: 'f' } as unknown as Parameters<typeof FilesView>[0]['session'];
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    const wait = () => act(async () => { await new Promise((done) => setTimeout(done, 200)); });
    const click = () => act(async () => host.querySelector<HTMLElement>('[data-path="blob.bin"]')!.click());
    try {
      await act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(FilesView, { session }))));
      await wait();
      await click();
      await wait();
      await click();
      await wait();
      between();
      await wait();
      expect(call.mock.calls.filter(([method]) => method === 'filesOpen')).toHaveLength(1);
      return host.querySelector('[data-testid="files-outside"]')?.textContent;
    } finally {
      await act(async () => root.unmount());
      host.remove();
    }
  };

  it('keeps the refusal', async () => {
    expect(await clicks(false, () => {})).toBe(en['files.preview.openRefused']);
    expect(await clicks(true, () => {})).toBe(en['files.preview.openedOutside']);
  });

  it('shows the answer that comes after it', async () => {
    let answer!: (opened: boolean) => void;
    expect(await clicks(new Promise((done) => { answer = done; }), () => answer(false))).toBe(en['files.preview.openRefused']);
  });
});

// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { ReferenceBubble } from './ReferenceBubble';

describe('opening an HTML result from Mighty Pet', () => {
  beforeEach(() => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  });
  afterEach(() => vi.unstubAllGlobals());

  it('binds both reads to the selected answer and never requests an unrelated diff', async () => {
    const paneId = 'local';
    const petOrigin = 'selected-answer';
    const path = 'output/card.html';
    const call = vi.fn(async (method: string, _args: unknown) => {
      if (method === 'referencePreview') {
        return { found: true, relativePath: path, preview: { kind: 'source', name: 'card.html', path, banners: [] } };
      }
      // The host refused the frame because another task started between the reads.
      return null;
    });
    const services = { bridge: { call }, store: new Store(), t: translator([en]) } as unknown as AppServices;
    const room = document.createElement('div');
    const root = createRoot(room);
    try {
      await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
        createElement(ReferenceBubble, { paneId, request: { path, line: null, rendered: true, petOrigin, seq: 1 }, top: 0, onClose: () => {} }))));
      expect(call).toHaveBeenCalledWith('referencePreview', { paneId, path, line: null, petOrigin });
      expect(call).toHaveBeenCalledWith('htmlFrame', { paneId, path, reference: true, petOrigin });
      expect(call).toHaveBeenCalledTimes(2);
      expect(room.querySelector('iframe')).toBeNull();
      expect(room.querySelector('[data-testid=html-failed]')).not.toBeNull();
    } finally {
      await act(async () => root.unmount());
    }
  });
});

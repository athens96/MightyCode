import { describe, expect, it, vi } from 'vitest';
import { Bridge, type HostPort } from './bridge';
import type { CallMessage, PushMessage } from './protocol';

function fakePort() {
  const sent: CallMessage[] = [];
  let listener: (event: { data: unknown }) => void = () => {};
  const port: HostPort = {
    postMessage: (message) => void sent.push(message as CallMessage),
    addEventListener: (_type, handler) => { listener = handler; },
  };
  return { port, sent, deliver: (data: unknown) => listener({ data }) };
}

describe('Bridge', () => {
  it('matches results to calls by id', async () => {
    const { port, sent, deliver } = fakePort();
    const bridge = new Bridge(port);
    const first = bridge.call<string>('getLocale');
    const second = bridge.call('selectSession', { id: 's1' });
    expect(sent).toEqual([{ kind: 'call', id: 1, method: 'getLocale' }, { kind: 'call', id: 2, method: 'selectSession', args: { id: 's1' } }]);
    deliver({ kind: 'result', id: 2, ok: false, error: 'no such pane' });
    deliver({ kind: 'result', id: 1, ok: true, value: 'en' });
    await expect(first).resolves.toBe('en');
    await expect(second).rejects.toThrow('no such pane');
  });

  it('hands pushes to the listener and ignores anything else', () => {
    const { port, deliver } = fakePort();
    const bridge = new Bridge(port);
    const pushed: PushMessage[] = [];
    bridge.onPush((message) => pushed.push(message));
    deliver('not json object');
    deliver({ kind: 'result', id: 99, ok: true });
    deliver({ kind: 'delta', sessions: [], removed: [] });
    expect(pushed).toEqual([{ kind: 'delta', sessions: [], removed: [] }]);
  });

  it('unpacks frame batches in exact order (pushes and results) and invokes onBatch once', async () => {
    const { port, deliver } = fakePort();
    const bridge = new Bridge(port);
    const order: string[] = [];
    let batchCalls = 0;
    bridge.onBatch((run) => {
      batchCalls += 1;
      order.push('batch:start');
      run();
      order.push('batch:end');
    });
    bridge.onPush((message) => order.push(`push:${message.kind}`));
    const pending = bridge.call<string>('ready');

    deliver({
      kind: 'batch',
      messages: [
        { kind: 'snapshot', rev: 1, snapshot: { version: 1, workspaces: [], sessions: [] } },
        { kind: 'delta', rev: 2, baseRev: 1, sessions: [], removed: [] },
        { kind: 'result', id: 1, ok: true, value: 'ok' },
      ],
    });

    await expect(pending).resolves.toBe('ok');
    expect(batchCalls).toBe(1);
    expect(order).toEqual(['batch:start', 'push:snapshot', 'push:delta', 'batch:end']);
  });

  it('survives a throwing listener on one batch item and still delivers remaining pushes and results', async () => {
    const { port, deliver } = fakePort();
    const bridge = new Bridge(port);
    const seen: string[] = [];
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      bridge.onPush((message) => {
        if (message.kind === 'snapshot') throw new Error('boom in first item');
        seen.push(message.kind);
      });
      const pending = bridge.call<string>('activatePane', { id: 'p1' });

      deliver({
        kind: 'batch',
        messages: [
          { kind: 'snapshot', rev: 1, snapshot: { version: 1, workspaces: [], sessions: [] } },
          { kind: 'delta', rev: 2, baseRev: 1, sessions: [], removed: [] },
          { kind: 'result', id: 1, ok: true, value: 'settled' },
        ],
      });

      await expect(pending).resolves.toBe('settled');
      expect(seen).toEqual(['delta']);
      expect(errorSpy).toHaveBeenCalledTimes(1);
    } finally {
      errorSpy.mockRestore();
    }
  });
});

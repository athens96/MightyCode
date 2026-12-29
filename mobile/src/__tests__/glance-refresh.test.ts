import { refreshWidget, type RefreshDeps } from '@/lib/glance/refresh';
import { createWidgetLayout } from '@/lib/glance/widget-layout';
import type { WidgetSnapshot } from '@/lib/glance/widget';
import { now, paired, salt, state, usage } from './glance-fixtures';

jest.mock('expo', () => ({ requireOptionalNativeModule: () => null }));
jest.mock('expo-secure-store', () => ({
  getItemAsync: async () => null, setItemAsync: async () => undefined, deleteItemAsync: async () => undefined,
}));

const { id } = paired();

function client(fail = false) {
  return {
    info: jest.fn(async () => {
      if (fail) throw new Error('offline');
      return { protocol: 1, hostId: id, hostName: 'Studio', appVersion: '0.8.6', platform: 'mac', capabilities: ['glance'] };
    }),
    state: jest.fn(async () => state()),
    glance: jest.fn(async () => usage()),
    bots: jest.fn(),
    loops: jest.fn(),
  };
}

function deps(reader = client(), tokens: Record<string, string> = { [id]: 'token' }) {
  const written: (WidgetSnapshot | null)[] = [];
  const result = {
    written,
    reader,
    end: jest.fn(),
    deps: {
      paired: async () => ({ hosts: [paired()], keys: {}, tokens, status: {}, clientId: salt }),
      read: (_host: string, use: (c: typeof reader, signal: AbortSignal) => Promise<unknown>) =>
        use(reader, new AbortController().signal),
      showNames: async () => false,
      write: async (snapshot: WidgetSnapshot | null) => { written.push(snapshot); },
      now: () => now,
    } as unknown as RefreshDeps,
  };
  result.deps.end = result.end;
  return result;
}

describe('the widget refresh button (MC-475)', () => {
  it('asks each computer once and writes the snapshot the app would write', async () => {
    const run = deps();
    await expect(refreshWidget(run.deps)).resolves.toBe(true);
    expect(run.reader.state).toHaveBeenCalledWith(expect.objectContaining({ wait: 0 }));
    expect(run.reader.glance).toHaveBeenCalledTimes(1);
    expect(run.reader.bots).not.toHaveBeenCalled();
    expect(run.written).toHaveLength(1);
    expect(run.written[0]).toMatchObject({ connected: 1, totalHosts: 1, active: 3, needsAttention: 1, quotaState: 'shared' });
    expect(run.written[0]!.tasks.every((task) => !task.title && !task.host)).toBe(true);
    expect(run.end).toHaveBeenCalledTimes(1);
  });

  it('keeps the last snapshot when no computer answers, and still ends the updating mark', async () => {
    const run = deps(client(true));
    await expect(refreshWidget(run.deps)).resolves.toBe(false);
    expect(run.written).toHaveLength(0);
    expect(run.end).toHaveBeenCalledTimes(1);
  });

  it('never asks a computer whose pairing has no secret left', async () => {
    const run = deps(client(), {});
    await expect(refreshWidget(run.deps)).resolves.toBe(false);
    expect(run.reader.info).not.toHaveBeenCalled();
    expect(run.end).toHaveBeenCalledTimes(1);
  });
});

describe('the widget layout setting (MC-475)', () => {
  it('reads the saved layout and falls back to the default for anything else', () => {
    expect(createWidgetLayout({ getHomeWidgetLayout: () => 'rings', setHomeWidgetLayout: async () => true }).get()).toBe('rings');
    expect(createWidgetLayout({ getHomeWidgetLayout: () => 'cost', setHomeWidgetLayout: async () => true }).get()).toBe('progress');
    expect(createWidgetLayout({ getHomeWidgetLayout: () => { throw new Error('x'); }, setHomeWidgetLayout: async () => true }).get())
      .toBe('progress');
  });

  it('saves a choice on the widget and tells the screen, and keeps the old one when the widget refuses', async () => {
    const save = jest.fn(async (layout: string) => layout !== 'rings');
    const setting = createWidgetLayout({ getHomeWidgetLayout: () => 'limits', setHomeWidgetLayout: save });
    const listener = jest.fn();
    setting.subscribe(listener);
    await setting.set('tasks');
    expect(save).toHaveBeenCalledWith('tasks');
    expect(setting.get()).toBe('tasks');
    expect(listener).toHaveBeenCalledTimes(1);
    await expect(setting.set('rings')).rejects.toThrow();
    expect(setting.get()).toBe('tasks');
  });

  it('is hidden where the widget cannot draw layouts', async () => {
    const setting = createWidgetLayout(null);
    expect(setting.supported).toBe(false);
    await expect(setting.set('rings')).rejects.toThrow();
  });
});

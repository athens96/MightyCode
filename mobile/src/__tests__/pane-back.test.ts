import { paneUpRoutes } from '@/lib/pane-back';

const route = (key: string, name: string) => ({ key, name });
const tabs = route('tabs', '(tabs)');
const host = route('host', 'host/[hostId]/index');
const pane = (key: string) => route(key, 'host/[hostId]/session/[sessionId]');
const loop = route('loop', 'host/[hostId]/loop/[loopId]');
const keys = (routes: { key: string }[] | undefined) => routes?.map((entry) => entry.key);

describe('paneUpRoutes (MC-484: back from a pane goes up to the agent list)', () => {
  it('drops the pane opened before this one, so back lands on the list', () => {
    expect(keys(paneUpRoutes([tabs, pane('a'), pane('b')], 'b'))).toEqual(['tabs', 'b']);
  });

  it('drops every screen between the pane and the nearest list', () => {
    expect(keys(paneUpRoutes([tabs, loop, pane('a'), pane('b')], 'b'))).toEqual(['tabs', 'b']);
    expect(keys(paneUpRoutes([tabs, host, pane('a'), pane('b')], 'b'))).toEqual(['tabs', 'host', 'b']);
  });

  it('leaves the stack alone when the list is already right below', () => {
    expect(paneUpRoutes([tabs, pane('a')], 'a')).toBeUndefined();
    expect(paneUpRoutes([tabs, host, pane('a')], 'a')).toBeUndefined();
  });

  it('leaves the stack alone when there is no list below, or the pane is not in it', () => {
    expect(paneUpRoutes([pane('a')], 'a')).toBeUndefined();
    expect(paneUpRoutes([loop, pane('a')], 'a')).toBeUndefined();
    expect(paneUpRoutes([tabs, pane('a')], 'missing')).toBeUndefined();
  });

  it('keeps the screens above the pane', () => {
    const files = route('files', 'host/[hostId]/workspace/[workspaceId]/files');
    expect(keys(paneUpRoutes([tabs, pane('a'), pane('b'), files], 'b'))).toEqual(['tabs', 'b', 'files']);
  });
});

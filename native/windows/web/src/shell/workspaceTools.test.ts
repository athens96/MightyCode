// @vitest-environment jsdom
// MC-563: the header's 도구 menu: what it lists for a local, SSH and mirrored workspace, and that its rows open the right thing.
import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import ko from '../../../../../locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { WorkspaceHeader } from './Chrome';
import { MenuHost } from './parts';
import type { HeaderModel } from './types';
import { toolItems, workspaceTools } from './workspaceTools';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const t = translator([ko]);
const git = { label: 'main', dirty: false, ahead: 0, behind: 0, help: 'main' };
const local: HeaderModel = { id: 'w1', name: 'App', path: '/app', git, filesEnabled: true, filesHelp: '', workMapEnabled: true, workMapHelp: '' };
const ids = (target: Parameters<typeof workspaceTools>[0]) => workspaceTools(target, t, () => {}).map((group) => group.map((tool) => tool.id));

let host: HTMLDivElement;
let root: Root;
const call = vi.fn(() => Promise.resolve(null));
const find = (id: string) => document.querySelector<HTMLButtonElement>(`[data-testid="${id}"]`);
const press = (id: string) => act(async () => find(id)!.click());
const show = (header: HeaderModel, layoutMode = 'tabs') => act(async () => root.render(
  createElement(ServicesContext.Provider, { value: { bridge: { call }, store: new Store(), t } as unknown as AppServices },
    createElement(MenuHost, null, createElement(WorkspaceHeader, { header, counts: undefined, layoutMode })))));

beforeEach(() => {
  vi.stubEnv('MODE', 'tauri');
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  call.mockClear();
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.unstubAllEnvs();
});

describe('workspaceTools', () => {
  it('groups the work and what the agents are given, and leaves out what does not work there', () => {
    expect(ids({ id: 'w', local: true, workMap: true, git: true })).toEqual([['git', 'tasks', 'workmap', 'issues'], ['agent-context', 'shared-memory']]);
    expect(ids({ id: 'w', local: true, workMap: false, git: false })).toEqual([['tasks', 'workmap', 'issues'], ['agent-context', 'shared-memory']]);
    expect(ids({ id: 'ssh', local: false, workMap: true })).toEqual([['workmap'], ['shared-memory']]);
    expect(ids({ id: 'mirror', local: false, workMap: false })).toEqual([['shared-memory']]);
  });

  it('says why the work map is off, and gives the sidebar the names alone', () => {
    const groups = workspaceTools({ id: 'w', local: true, workMap: false, workMapHelp: 'not a repository', git: false }, t, () => {});
    expect(toolItems(groups, true).find((item) => item.testId === 'open-workmap')).toMatchObject({ disabled: true, hint: 'not a repository' });
    const plain = toolItems(groups, false);
    expect(plain.filter((item) => item.separator)).toHaveLength(1);
    expect(plain.every((item) => !item.hint && !item.icon)).toBe(true);
  });
});

describe('the workspace header', () => {
  it('keeps three buttons and the 도구 menu, whose rows open their panels', async () => {
    await show(local);
    expect([...host.querySelectorAll('.header-actions button')].map((b) => b.getAttribute('data-testid'))).toEqual(['open-files', 'open-conversation-search', 'layout-select', 'open-tools']);
    const opened: string[] = [];
    const events = { 'open-git': 'open-git-workbench', 'open-tasks': 'open-tasks', 'open-issues': 'open-issues', 'open-agent-context': 'open-agent-context', 'open-shared-memory': 'open-shared-memory' };
    for (const [id, name] of Object.entries(events)) {
      window.addEventListener('mighty:' + name, (event) => opened.push(name + ':' + (event as CustomEvent).detail.workspaceId), { once: true });
      await press('open-tools');
      expect(find(id)!.querySelector('.menu-hint')!.textContent).not.toBe('');
      await press(id);
      expect(find('menu')).toBeNull();
    }
    expect(opened).toEqual(Object.values(events).map((name) => name + ':w1'));
    await press('open-tools');
    await press('open-workmap');
    expect(call).toHaveBeenCalledWith('openWorkMap', { workspaceId: 'w1' });
  });

  it('offers only layouts that change something', async () => {
    await show(local, 'custom');
    expect(find('layout-select')!.title).toContain(ko['layout.mode.custom']);
    await press('layout-select');
    expect(find('layout-preset-custom')).toBeNull();
    await press('layout-preset-columns');
    expect(call).toHaveBeenCalledWith('applyLayoutPreset', { preset: 'columns' });
  });

  it('offers the way back to the arrangement the focus layout keeps', async () => {
    await show(local, 'focus');
    await press('layout-select');
    await press('layout-preset-custom');
    expect(call).toHaveBeenCalledWith('applyLayoutPreset', { preset: 'custom' });
  });
});

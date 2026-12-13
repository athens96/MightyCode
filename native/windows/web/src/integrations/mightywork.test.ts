// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { linkedIssueLabel, linkedIssueTitle } from '../pane/WorktreeBar';
import { filterIntegrationItems, IssuePickerPanel } from './IssuePickerPanel';
import { trackerStatus } from './TrackerSettings';

const task = {
  source: 'mightywork_task', key: 'MC-42', title: 'Capture', stage: 'qa', tags: ['desktop'],
  body: 'Check capture', checklist: [{ text: 'Report', done: false }], formattedContext: '[MightyWork MC-42] Capture',
} as const;

it('keeps MightyWork key, title and tag search separate from other issue sources', () => {
  const result = filterIntegrationItems([
    { ...task, tags: [...task.tags] },
    { source: 'jira_issue', key: task.key, title: task.title, tags: [...task.tags] },
  ], { tab: 'mightywork', filter: 'mine', query: 'mc-42 cap desk' });
  expect(result).toEqual([task]);
  const linked = { source: 'mightywork', key: task.key, title: task.title };
  expect(linkedIssueLabel(linked)).toBe('MightyWork MC-42');
  expect(linkedIssueTitle(linked)).toBe('MightyWork · MC-42 · Capture');
});

it('enables MightyWork for one workspace and passes the task source through the picker actions', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const root = createRoot(document.createElement('div'));
  const tracker = { ...trackerStatus(null, 'mightywork'), connected: true, hubAuth: true };
  const status = { workspaceId: 'w', githubRepo: 'owner/repo', isGitRepo: true, trackers: [tracker] };
  const call = vi.fn(async (name: string, args: Record<string, unknown>) => {
    switch (name) {
      case 'integrationsStatus': return status;
      case 'integrationsTrackerSave': return { ...status, trackers: [{ ...tracker, ...args }] };
      case 'integrationsTrackerTest': return { ok: true, user: 'MC' };
      case 'integrationsList': return { items: args.tab === 'mightywork' ? [task] : [] };
      case 'integrationsDetail': return { item: task };
    }
  });
  const services = { bridge: { call }, store: { dispatch: vi.fn() }, t: translator([en]) } as unknown as AppServices;
  const attach = vi.fn();
  const button = (id: string) => document.querySelector<HTMLButtonElement>('[data-testid="' + id + '"]');
  const click = async (id: string) => act(async () => button(id)!.click());
  try {
    await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
      createElement(IssuePickerPanel, {
        open: true, workspaceId: 'w', paneId: 'p', initialSettingsOpen: true, onClose: vi.fn(), onAttachToComposer: attach,
      }))));
    expect(button('issue-picker-tab-mightywork')).toBeNull();
    await click('tracker-settings-tab-mightywork');
    expect(document.body.textContent).toContain(services.t('integrations.tracker.hubAuth'));
    expect(button('tracker-disconnect-mightywork')).toBeNull();
    expect(document.getElementById('tracker-site-mightywork')).toBeNull();
    await click('tracker-enabled-mightywork');
    expect(button('tracker-save-mightywork')?.disabled).toBe(true);
    await act(async () => {
      const project = document.getElementById('tracker-project-mightywork')!;
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(project, ' MC ');
      project.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await click('tracker-test-mightywork');
    expect(call).toHaveBeenCalledWith('integrationsTrackerSave', expect.objectContaining({
      workspaceId: 'w', tracker: 'mightywork', enabled: true, project: 'MC', token: '',
      writeStart: false, writePr: false, writeMerge: false, commentPr: false,
    }));
    expect(call).toHaveBeenCalledWith('integrationsTrackerTest', { workspaceId: 'w', tracker: 'mightywork' });
    await click('issue-picker-tab-mightywork');
    expect(call).toHaveBeenCalledWith('integrationsList', { workspaceId: 'w', tab: 'mightywork', query: '', filter: 'open' });
    await click('issue-picker-filter-mine');
    expect(call).toHaveBeenCalledWith('integrationsList', { workspaceId: 'w', tab: 'mightywork', query: '', filter: 'mine' });
    expect(call).toHaveBeenCalledWith('integrationsDetail', { workspaceId: 'w', source: task.source, key: task.key });
    expect(document.body.textContent).toContain('0/1');
    await click('issue-picker-attach');
    expect(attach).toHaveBeenCalledWith(task.formattedContext);
    for (const mode of ['pane', 'worktree']) {
      await click('issue-picker-start-' + mode);
      expect(call).toHaveBeenCalledWith('integrationsStart', {
        workspaceId: 'w', source: task.source, key: task.key, mode, autoSend: false,
      });
    }
  } finally {
    await act(async () => root.unmount());
    vi.unstubAllGlobals();
  }
});

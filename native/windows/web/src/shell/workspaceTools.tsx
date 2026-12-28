// MC-563: what a workspace offers besides its panes, in one place, so the header's 도구 menu and the sidebar's right-click
// menu list the same things in the same order under the same names. A workspace on another machine gets only what works there.
import type { Translate } from '../i18n/locale';
import { Icon, type IconName } from '../icons/Icon';
import type { MenuItem } from './parts';

export interface ToolTarget {
  id: string;
  /** This computer's folder: the others run on another machine. */
  local: boolean;
  /** Whether the work map can be read there, and why not. */
  workMap: boolean;
  workMapHelp?: string;
  /** Whether the folder is a Git repository (undefined: not known here, so offered). */
  git?: boolean;
  /** `null`: the folder itself, not the pane at work (the sidebar's menu, whose workspace may not be the one on screen). */
  paneId?: null;
}

interface Tool {
  id: string;
  label: string;
  hint: string;
  icon: IconName;
  run: () => void;
  disabled?: boolean;
}

/** The tools of `target` in two groups: the project's work, then what its agents are given. */
export function workspaceTools(target: ToolTarget, t: Translate, call: (method: string, args?: unknown) => void): Tool[][] {
  const desktop = import.meta.env.MODE === 'tauri';
  const open = (name: string, detail: Record<string, unknown> = {}) => () =>
    void window.dispatchEvent(new CustomEvent('mighty:' + name, { detail: { workspaceId: target.id, paneId: target.paneId, ...detail } }));
  const project: Tool[] = [];
  if (desktop && target.local && target.git !== false) project.push(
    { id: 'git', label: t('git.workbench.open'), hint: t('header.tools.gitHint'), icon: 'git-branch', run: open('open-git-workbench') });
  if (desktop && target.local) project.push(
    { id: 'tasks', label: t('projectTasks.open'), hint: t('header.tools.tasksHint'), icon: 'play', run: open('open-tasks') });
  if (target.workMap || target.local) project.push({
    id: 'workmap', label: t('workMap.open'), hint: target.workMap ? t('header.tools.workMapHint') : target.workMapHelp ?? '', icon: 'map',
    disabled: !target.workMap, run: () => call('openWorkMap', { workspaceId: target.id }),
  });
  if (desktop && target.local) project.push(
    { id: 'issues', label: t('integrations.menu.browse'), hint: t('header.tools.issuesHint'), icon: 'list-todo', run: open('open-issues', { settingsOpen: false }) });
  const agents: Tool[] = [];
  if (desktop && target.local) agents.push(
    { id: 'agent-context', label: t('agentContext.open'), hint: t('header.tools.agentContextHint'), icon: 'file-text', run: open('open-agent-context') });
  if (desktop) agents.push(
    { id: 'shared-memory', label: t('sharedMemory.open'), hint: t('header.tools.sharedMemoryHint'), icon: 'brain', run: open('open-shared-memory') });
  return [project, agents].filter((group) => group.length > 0);
}

/** The groups as menu rows with a line between them; `hints` adds the icon and the line that says what each is for. */
export function toolItems(groups: Tool[][], hints: boolean): MenuItem[] {
  return groups.flatMap((group, index) => [
    ...(index > 0 ? [{ separator: true }] : []),
    ...group.map((tool): MenuItem => ({
      label: tool.label, action: tool.run, disabled: tool.disabled,
      ...(hints ? { hint: tool.hint, icon: <Icon name={tool.icon} size={14} weight={1.75} />, testId: 'open-' + tool.id } : {}),
    })),
  ]);
}

import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from './app/context';
import { translator } from './i18n/locale';
import { ApprovalCard } from './shell/ReportBox';
import { pickLoopAgent } from './loops/LoopCreateSheet';
import botHomeSource from './shell/BotHome.tsx?raw';
import reportBoxSource from './shell/ReportBox.tsx?raw';
import shellSource from './shell/Shell.tsx?raw';
import gitWorkbenchSource from './git/GitWorkbenchPanel.tsx?raw';
import timelineSource from './mighty/Timeline.tsx?raw';

const t = translator([en]);

describe('web UI audit fixes', () => {
  it('ApprovalCard disables Run when automation is paused while keeping Skip enabled', () => {
    const approval = {
      id: 'app-1',
      key: 'ci-fix',
      inbox: 'inbox-1',
      name: 'ci-fix',
      workspace: 'app',
      what: 'run npm test',
      at: '2026-11-30T01:00:00Z',
      event: { id: 'ev-1', source: 'github', type: 'ci_failed', subject: 'PR#12', title: 'Build failed', time: '2026-11-30T01:00:00Z', detail: '', fields: {} },
    };
    const renderCard = (paused: boolean) =>
      renderToStaticMarkup(
        createElement(
          ServicesContext.Provider,
          { value: { t } as unknown as AppServices },
          createElement(ApprovalCard, { approval, busy: false, paused, onDecide: () => {} }),
        ),
      );

    const pausedHtml = renderCard(true);
    expect(pausedHtml).toMatch(/disabled=""[^>]*data-testid="approval-run"|data-testid="approval-run"[^>]*disabled=""/);
    expect(pausedHtml).not.toMatch(/disabled=""[^>]*data-testid="approval-skip"|data-testid="approval-skip"[^>]*disabled=""/);

    const activeHtml = renderCard(false);
    expect(activeHtml).not.toMatch(/disabled=""[^>]*data-testid="approval-run"/);
  });

  it('pickLoopAgent falls back to an available CLI when Claude is unavailable', () => {
    const agents = [
      { id: 'claude', label: 'Claude', available: false, models: [], permissions: [] },
      { id: 'codex', label: 'Codex', available: true, models: [], permissions: [] },
      { id: 'gemini', label: 'Gemini', available: true, models: [], permissions: [] },
    ];
    expect(pickLoopAgent(agents, null)).toBe('codex');
    expect(pickLoopAgent(agents, 'claude')).toBe('codex');
    expect(pickLoopAgent(agents, 'gemini')).toBe('gemini');
  });

  it('keeps BotHome marked as a page overlay, guards approval removal on ok===true, preserves explicit null paneId in Shell, blocks staging truncated hunks, and keeps Timeline setOpen pure', () => {
    expect(botHomeSource).toContain('data-page-overlay=""');
    expect(reportBoxSource).toContain('if (answer.ok === true)');
    expect(shellSource).toContain("detail?.paneId !== undefined ? detail.paneId : activePaneId");
    expect(gitWorkbenchSource).toContain('!diff.truncated && hunk.rawPatch.length > 0');
    expect(timelineSource).not.toMatch(/setOpen\(\(s\)\s*=>\s*\{[^}]*onOpenRow/);
  });
});

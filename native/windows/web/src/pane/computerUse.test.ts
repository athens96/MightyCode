import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import type { Card } from '../cards/types';
import type { LogEntry, RunSession } from '../store/models';
import {
  classifyComputerUseText,
  detectComputerUseActivity,
  shouldShowMacPermissionBar,
  type ComputerUsePermissions,
} from './computerUse';
import { ComputerUseHeaderBadge } from './ComputerUseBar';

function makeSession(status: RunSession['status'], logs: LogEntry[] = []): RunSession {
  return {
    id: 'pane-1',
    workspaceId: 'ws-1',
    kind: 'claude',
    provider: 'claude',
    title: 'Claude',
    status,
    logs,
  } as RunSession;
}

describe('computer-use pane detection and permission bar rules (MC-170)', () => {
  it('recognizes local MCP actions without showing message text or private URL details in the header', () => {
    for (const [tool, role] of [['mighty_computer', 'screen'], ['mighty_browser_research', 'browser'], ['mighty_web_test', 'browser'], ['mighty_browser_shared_tab', 'browser']]) {
      const running = makeSession('running', [{
        id: '1', kind: 'system', text: '', timestamp: '2026-12-14T00:00:00Z',
        activity: { id: 'a1', provider: 'codex', kind: 'tool', state: 'running', toolName: 'mcp__mighty_terminal__' + tool, summary: 'private details' },
      }]);
      expect(detectComputerUseActivity(running, [])).toEqual({ role, tool, summary: tool, waiting: false });
    }
    expect(classifyComputerUseText('A note mentions mighty_computer')).toBeNull();
  });
  it('classifies screen and browser commands while ignoring benign text mentions', () => {
    expect(classifyComputerUseText('cua-driver click --app Safari --ref e3')).toEqual({ role: 'screen', tool: 'cua-driver' });
    expect(classifyComputerUseText('cua-driver · click (Safari)')).toEqual({ role: 'screen', tool: 'cua-driver' });
    expect(classifyComputerUseText('cua\u200B-driver screenshot')).toEqual({ role: 'screen', tool: 'cua-driver' });
    expect(classifyComputerUseText('npx @vercel-labs/agent-desktop@0.4.2 snap')).toEqual({ role: 'screen', tool: 'agent-desktop' });
    expect(classifyComputerUseText('agent-browser open http://localhost:4100')).toEqual({ role: 'browser', tool: 'agent-browser' });
    expect(classifyComputerUseText('playwright-cli · open (http://localhost:4100)')).toEqual({ role: 'browser', tool: 'playwright-cli' });

    // Benign commands must not false-positive.
    expect(classifyComputerUseText('git commit -m "docs: cua-driver and agent-browser"')).toBeNull();
    expect(classifyComputerUseText('grep playwright-cli README.md')).toBeNull();
    expect(classifyComputerUseText('npm test')).toBeNull();
  });

  it('shows no header indicator on idle panes and surfaces active/waiting computer-use activities', () => {
    const idle = makeSession('idle', [
      {
        id: '1',
        kind: 'system',
        text: '',
        timestamp: '2026-12-05T00:00:00Z',
        activity: { id: 'a1', provider: 'claude', kind: 'tool', state: 'completed', summary: 'cua-driver · click (Safari)' },
      },
    ]);
    expect(detectComputerUseActivity(idle, [])).toBeNull();

    const running = makeSession('running', [
      {
        id: '2',
        kind: 'system',
        text: '',
        timestamp: '2026-12-05T00:00:01Z',
        activity: { id: 'a2', provider: 'claude', kind: 'tool', state: 'running', summary: 'cua-driver · click (Safari)' },
      },
    ]);
    expect(detectComputerUseActivity(running, [])).toEqual({
      role: 'screen',
      tool: 'cua-driver',
      summary: 'cua-driver · click (Safari)',
      waiting: false,
    });

    const card: Card = {
      kind: 'permission',
      requestId: 'req-1',
      title: 'Run shell command',
      tool: 'Bash',
      headline: 'agent-browser · open (http://localhost:3000)',
      fields: [{ label: 'Command', value: 'agent-browser open http://localhost:3000', code: true }],
      canAllow: true,
      inputJson: '{}',
      rawJson: 'Raw JSON',
      onceOnly: 'This request only',
      deny: 'Deny',
      allowOnce: 'Allow once',
    };
    expect(detectComputerUseActivity(makeSession('idle'), [card])).toEqual({
      role: 'browser',
      tool: 'agent-browser',
      summary: 'agent-browser · open (http://localhost:3000)',
      waiting: true,
    });
  });

  it('shows the macOS permission bar only on local non-mirrored screen-hand activity with missing permissions', () => {
    const screenAct = { role: 'screen' as const, tool: 'cua-driver', summary: 'cua-driver · click', waiting: false };
    const browserAct = { role: 'browser' as const, tool: 'agent-browser', summary: 'agent-browser · open', waiting: false };
    const missing: ComputerUsePermissions = { applicable: true, accessibility: false, screenRecording: true, granted: false };
    const granted: ComputerUsePermissions = { applicable: true, accessibility: true, screenRecording: true, granted: true };
    const windows: ComputerUsePermissions = { applicable: false, accessibility: true, screenRecording: true, granted: true };

    expect(shouldShowMacPermissionBar(screenAct, missing, false, false)).toBe(true);
    expect(shouldShowMacPermissionBar(screenAct, granted, false, false)).toBe(false);
    expect(shouldShowMacPermissionBar(screenAct, windows, false, false)).toBe(false);
    expect(shouldShowMacPermissionBar(browserAct, missing, false, false)).toBe(false);
    expect(shouldShowMacPermissionBar(screenAct, missing, true, false)).toBe(false);
    expect(shouldShowMacPermissionBar(screenAct, missing, false, true)).toBe(false);
  });

  it('keeps bounded O(1) scan time on large 10,000-entry session logs', () => {
    const logs: LogEntry[] = [];
    for (let i = 0; i < 10_000; i++) {
      logs.push({ id: String(i), kind: 'output', text: 'normal output line', timestamp: '2026-12-05T00:00:00Z' });
    }
    logs.push({
      id: 'last',
      kind: 'system',
      text: '',
      timestamp: '2026-12-05T00:00:02Z',
      activity: { id: 'a-last', provider: 'claude', kind: 'tool', state: 'running', summary: 'agent-browser · open' },
    });
    const session = makeSession('running', logs);
    // The quickest of five: a busy machine may stop any single one of them for longer than the budget.
    const times = Array.from({ length: 5 }, () => {
      const t0 = performance.now();
      expect(detectComputerUseActivity(session, [])?.role).toBe('browser');
      return performance.now() - t0;
    });
    expect(Math.min(...times)).toBeLessThan(20);
  });

  it('renders accessible pane header indicator with circular dot and live status text', () => {
    const t = (key: string, subs?: Readonly<Record<string, string | number>>) => {
      if (key === 'computerUse.role.screen') return '화면 조작';
      if (key === 'computerUse.pane.activeLine') return `${subs?.role} · ${subs?.summary}`;
      if (key === 'computerUse.pane.waitingLine') return `${subs?.role} 승인 대기 · ${subs?.summary}`;
      return key;
    };
    const services = { t } as unknown as AppServices;

    const emptyHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services }, createElement(ComputerUseHeaderBadge, { activity: null })),
    );
    expect(emptyHtml).toBe('');

    const activeHtml = renderToStaticMarkup(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(ComputerUseHeaderBadge, {
          activity: { role: 'screen', tool: 'cua-driver', summary: 'cua-driver · click (Safari)', waiting: false },
        }),
      ),
    );
    expect(activeHtml).toContain('role="status"');
    expect(activeHtml).toContain('aria-live="polite"');
    expect(activeHtml).toContain('data-testid="pane-computer-use"');
    expect(activeHtml).toContain('computer-use-dot');
    expect(activeHtml).toContain('화면 조작 · cua-driver · click (Safari)');

    const waitingHtml = renderToStaticMarkup(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(ComputerUseHeaderBadge, {
          activity: { role: 'screen', tool: 'cua-driver', summary: 'cua-driver · click', waiting: true },
        }),
      ),
    );
    expect(waitingHtml).toContain('is-waiting');
    expect(waitingHtml).toContain('화면 조작 승인 대기 · cua-driver · click');
  });
});

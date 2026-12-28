import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { StatusBar } from './Chrome';
import { filterWorkspaces } from './filter';
import { isMenuPush, runAction } from './menu';
import { nextMenuItem } from './parts';
import { Shell } from './Shell';
import { Sidebar } from './Sidebar';
import { macShortcutAction, shortcutAction } from './shortcuts';
import type { ShellModel } from './types';
import { TerminalView } from '../panes/terminal/TerminalView';
import type { RunSession } from '../store/models';

const key = (code: string, extra: Partial<{ key: string; ctrlKey: boolean; shiftKey: boolean; altKey: boolean }> = {}) =>
  ({ key: extra.key ?? '', code, ctrlKey: extra.ctrlKey ?? true, shiftKey: extra.shiftKey ?? false, altKey: extra.altKey ?? false, metaKey: false });

describe('sidebar search (AddPaneMenu.Filtered)', () => {
  const list = [{ name: 'Alpha', path: 'C:\\work\\alpha' }, { name: 'Beta', path: 'D:\\Projects\\b' }];
  it('matches name or path, case-insensitively, trimmed', () => {
    expect(filterWorkspaces(list, '  ALP ').map((w) => w.name)).toEqual(['Alpha']);
    expect(filterWorkspaces(list, 'projects').map((w) => w.name)).toEqual(['Beta']);
    expect(filterWorkspaces(list, '   ')).toHaveLength(2);
    expect(filterWorkspaces(list, 'zzz')).toHaveLength(0);
  });
});

describe('shortcuts (spec section 8)', () => {
  it('maps the window keys', () => {
    expect(shortcutAction(key('KeyO'))).toBe('openFolder');
    expect(shortcutAction(key('KeyN'))).toBe('newPane');
    expect(shortcutAction(key('KeyK'))).toBe('search');
    expect(shortcutAction(key('KeyB'))).toBe('toggleSidebar');
    expect(shortcutAction(key('KeyT'))).toBe('newShell');
    expect(shortcutAction(key('Comma'))).toBe('settings');
    expect(shortcutAction(key('KeyE', { shiftKey: true }))).toBe('files');
    expect(shortcutAction(key('KeyU', { shiftKey: true }))).toBe('nextAttention');
    expect(shortcutAction(key('KeyU'))).toBeNull();
    expect(shortcutAction(key('F1', { key: 'F1', ctrlKey: false }))).toBe('help');
    expect(shortcutAction(key('Equal'))).toBe('textLarger');
    expect(shortcutAction(key('Minus'))).toBe('textSmaller');
    expect(shortcutAction(key('Digit0'))).toBe('textReset');
    expect(shortcutAction(key('Digit1'))).toBe('tabWorkspaces');
    expect(shortcutAction(key('Digit2'))).toBe('tabBots');
  });
  it('leaves other keys alone', () => {
    expect(shortcutAction(key('KeyA'))).toBeNull();
    expect(shortcutAction(key('KeyO', { ctrlKey: false }))).toBeNull();
    expect(shortcutAction(key('KeyO', { altKey: true }))).toBeNull();
  });
});

describe("the Mac's shortcuts and menu (D9, the Rust host on macOS only)", () => {
  const mac = (code: string, extra: Partial<{ key: string; ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }> = {}) =>
    ({ key: extra.key ?? '', code, ctrlKey: extra.ctrlKey ?? false, shiftKey: extra.shiftKey ?? false, altKey: extra.altKey ?? false, metaKey: extra.metaKey ?? true });
  it('maps the menu bar keys with ⌘', () => {
    expect(macShortcutAction(mac('KeyO'))).toBe('openFolder');
    expect(macShortcutAction(mac('KeyN'))).toBe('newPane');
    expect(macShortcutAction(mac('KeyK'))).toBe('search');
    expect(macShortcutAction(mac('KeyT'))).toBe('newShell');
    expect(macShortcutAction(mac('Comma'))).toBe('settings');
    expect(macShortcutAction(mac('KeyE', { shiftKey: true }))).toBe('files');
    expect(macShortcutAction(mac('KeyU', { shiftKey: true }))).toBe('nextAttention');
    expect(macShortcutAction(mac('Slash', { key: '?', shiftKey: true }))).toBe('help');
    // A layout whose ? is elsewhere (French: ⇧, on the M key's place) still reaches help.
    expect(macShortcutAction(mac('KeyM', { key: '?', shiftKey: true }))).toBe('help');
    expect(macShortcutAction(mac('Slash', { key: '/', shiftKey: false }))).toBeNull();
    expect(macShortcutAction(mac('KeyS', { ctrlKey: true }))).toBe('toggleSidebar');
    expect(macShortcutAction(mac('Equal'))).toBe('textLarger');
    expect(macShortcutAction(mac('Minus'))).toBe('textSmaller');
    expect(macShortcutAction(mac('Digit0'))).toBe('textReset');
    expect(macShortcutAction(mac('Digit1'))).toBe('tabWorkspaces');
    expect(macShortcutAction(mac('Digit2'))).toBe('tabBots');
  });
  it('leaves Ctrl keys to the text fields and ⌘ keys of its own to the system', () => {
    expect(macShortcutAction(mac('KeyK', { metaKey: false, ctrlKey: true }))).toBeNull();
    expect(macShortcutAction(mac('KeyB'))).toBeNull();
    expect(macShortcutAction(mac('KeyC'))).toBeNull();
    expect(macShortcutAction(mac('KeyO', { altKey: true }))).toBeNull();
  });
  it("takes only the menu's actions from the host", () => {
    expect(isMenuPush({ kind: 'menu', action: 'workMap' } as { kind: string })).toBe(true);
    expect(isMenuPush({ kind: 'menu', action: 'newCodexPane' } as { kind: string })).toBe(true);
    expect(isMenuPush({ kind: 'menu', action: 'newAntigravityPane' } as { kind: string })).toBe(true);
    expect(isMenuPush({ kind: 'menu', action: 'dashboard' } as { kind: string })).toBe(true);
    expect(isMenuPush({ kind: 'menu', action: 'layoutGrid' } as { kind: string })).toBe(true);
    expect(isMenuPush({ kind: 'menu', action: 'layoutColumns' } as { kind: string })).toBe(true);
    expect(isMenuPush({ kind: 'menu', action: 'layoutFocus' } as { kind: string })).toBe(true);
    expect(isMenuPush({ kind: 'menu', action: 'layoutTabs' } as { kind: string })).toBe(true);
    expect(isMenuPush({ kind: 'menu', action: 'quit' } as { kind: string })).toBe(false);
    expect(isMenuPush({ kind: 'host' })).toBe(false);
  });
  it('routes agent creation, dashboard toggle, and layout presets from menu actions', () => {
    const calls: Array<[string, unknown]> = [];
    const call = (method: string, args?: unknown) => { calls.push([method, args]); return Promise.resolve(null); };
    const snap = { sidebarCollapsed: false, activeWorkspaceId: 'ws-1', workspaces: [], sessions: [] } as unknown as Parameters<typeof runAction>[2];
    runAction('newCodexPane', call, snap, () => {});
    runAction('newAntigravityPane', call, snap, () => {});
    runAction('dashboard', call, snap, () => {}, false);
    runAction('dashboard', call, snap, () => {}, true);
    runAction('layoutGrid', call, snap, () => {});
    runAction('layoutTabs', call, snap, () => {});
    runAction('nextAttention', call, snap, () => {});
    expect(isMenuPush({ kind: 'menu', action: 'nextAttention' } as { kind: string })).toBe(true);
    expect(calls).toEqual([
      ['newPane', { kind: 'claude', provider: 'codex' }],
      ['newPane', { kind: 'claude', provider: 'gemini' }],
      ['showDashboard', undefined],
      ['hideDashboard', undefined],
      ['applyLayoutPreset', { preset: 'grid' }],
      ['applyLayoutPreset', { preset: 'tabs' }],
      ['attentionNext', undefined],
    ]);
  });
});

describe('usage reset link validation (Chrome.tsx)', () => {
  const services = {
    bridge: { call: () => Promise.resolve(null) },
    store: new Store(),
    t: translator([{}]),
  } as unknown as AppServices;

  const renderStatus = (url: string) => {
    const shell = {
      status: { machine: 'local', panes: '1', running: '0' },
      usage: {
        title: 'Usage',
        refreshLabel: 'Refresh',
        refreshTooltip: 'Refresh',
        refreshing: false,
        shared: '',
        cards: [{
          provider: 'claude',
          name: 'Claude',
          title: 'Claude',
          beta: false,
          windows: [],
          reset: { title: 'Reset', rows: [], link: 'Open guide', url },
        }],
      },
    } as unknown as ShellModel;
    return renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services },
        createElement(StatusBar, { shell, usageOpen: true, setUsageOpen: () => {} })),
    );
  };

  it('enables valid http/https reset URLs and disables unsafe schemes', () => {
    const valid = renderStatus('https://example.com/reset');
    expect(valid).toContain('Open guide');
    expect(valid).not.toMatch(/<button[^>]*disabled=""[^>]*>Open guide<\/button>/);

    const invalid = renderStatus('javascript:alert(1)');
    expect(invalid).toMatch(/<button[^>]*disabled=""[^>]*>Open guide<\/button>/);
  });

  it('renders a compact status-bar usage refresh button beside usage chips', () => {
    const shell = {
      status: {
        machine: 'local',
        panes: '1',
        running: '0',
        chips: [{ provider: 'codex', name: 'Codex 세션 20%', words: [{ text: '세션 20%', warning: false, forecast: { text: '예상 104%', warning: true } }, { text: '주간 5%', warning: false }] }],
        chipsTitle: 'Account usage',
        chipsTooltip: 'Show account usage',
      },
      usage: {
        title: 'Usage',
        refreshLabel: 'Refresh usage',
        refreshTooltip: 'Refresh account usage now',
        refreshing: false,
        shared: '',
        cards: [],
      },
    } as unknown as ShellModel;
    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services },
        createElement(StatusBar, { shell, usageOpen: false, setUsageOpen: () => {} })),
    );
    expect(html).toContain('data-testid="usage-chips"');
    expect(html).toContain('data-testid="status-usage-refresh"');
    expect(html).toContain('title="Refresh account usage now"');
    // MC-564: the forecast stands beside its window and warns when the limit runs out before the reset.
    expect(html.match(/usage-chip-forecast/g)).toHaveLength(1);
    expect(html).toContain('<span class="usage-chip-forecast tone-text-wait">(예상 104%)</span>');
  });
});

describe('MenuHost keyboard navigation & unconditional hooks', () => {
  it('cycles enabled menu items via ArrowDown, ArrowUp, Home and End', () => {
    const items = ['rename', 'focus', 'close'];
    expect(nextMenuItem(items, null, 'ArrowDown')).toBe('rename');
    expect(nextMenuItem(items, 'rename', 'ArrowDown')).toBe('focus');
    expect(nextMenuItem(items, 'close', 'ArrowDown')).toBe('rename');
    expect(nextMenuItem(items, 'rename', 'ArrowUp')).toBe('close');
    expect(nextMenuItem(items, 'close', 'Home')).toBe('rename');
    expect(nextMenuItem(items, 'rename', 'End')).toBe('close');
    expect(nextMenuItem([], null, 'ArrowDown')).toBeNull();
    expect(nextMenuItem(items, 'rename', 'Tab')).toBeNull();
  });

  it('calls hooks unconditionally in Shell and TerminalView during SSR', () => {
    const store = new Store();
    const services = {
      bridge: { call: () => Promise.resolve(null) },
      store,
      t: translator([{ 'launch.preparing': 'Preparing…', 'terminal.accessibility': 'Terminal' }]),
    } as unknown as AppServices;

    const shellHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services }, createElement(Shell)),
    );
    expect(shellHtml).toContain('Preparing…');

    const session = { id: 'term-1', workspaceId: 'w1', title: 'Shell', kind: 'shell', provider: 'claude', status: 'idle', draft: '', logs: [] } as unknown as RunSession;
    const termHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services }, createElement(TerminalView, { session })),
    );
    expect(termHtml).toContain('data-testid="terminal-pane"');
  });
});

describe('Sidebar remote server connect button', () => {
  it('renders an inline icon connect button for disconnected saved servers and hides it once connected', () => {
    const store = new Store();
    const counts = { questions: 0, permissions: 0, errors: 0, running: 0, done: 0, stopped: 0, idle: 0 };
    store.dispatch({
      kind: 'snapshot',
      snapshot: { workspaces: [], sessions: [], theme: 'dark' } as unknown as Parameters<Store['dispatch']>[0] extends { kind: 'snapshot'; snapshot: infer S } ? S : never,
    });
    store.dispatch({
      kind: 'shell',
      shell: {
        version: '0.5.8',
        dialogOpen: false,
        panes: [],
        entry: counts,
        workspaces: [],
        servers: [
          { id: 'studio', title: '원격 · studio', line: '100.64.0.2:43137 · 연결 전', state: '연결 전', tone: 'idle', connected: false, known: true, help: '' },
          { id: 'laptop', title: '원격 · laptop', line: '100.64.0.3:43137 · 연결됨', state: '연결됨', tone: 'done', connected: true, known: true, help: '' },
          { id: 'orphan', title: '원격 · orphan', line: '', state: '', tone: 'idle', connected: false, known: false, help: '' },
        ],
        status: { machine: 'local', panes: '0', running: '0', updateHelp: '', setup: false, chipsTitle: '', chipsTooltip: '' },
        setupNeeded: false,
      },
    });
    const services = {
      bridge: { call: () => Promise.resolve(null) },
      store,
      t: translator([{ 'remote.mirror.connect': '연결', 'tooltip.sidebar.serverConnect': '{server} 연결' }]),
    } as unknown as AppServices;

    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services }, createElement(Sidebar)),
    );
    expect(html).toContain('data-testid="sidebar-remote-server-connect-studio"');
    expect(html).toMatch(/data-testid="sidebar-remote-server-connect-studio"><svg class="icon"[^>]*>.*<span>연결<\/span><\/button>/);
    expect(html).not.toContain('data-testid="sidebar-remote-server-connect-laptop"');
    expect(html).not.toContain('data-testid="sidebar-remote-server-connect-orphan"');
    expect(html).toContain('data-testid="sidebar-remote-server-menu-studio"');
    expect(html).toContain('data-testid="sidebar-remote-server-menu-laptop"');
  });
});

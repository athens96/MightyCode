// @vitest-environment jsdom
// The progress panel's background section (macOS MightyGraphProgressPanel backgroundSection, Core FlowSteps.BackgroundOf): under the steps, headed
// 백그라운드 with running/total, a line per command or sub-agent with its mark and time, a count of the rest, and nothing while the panel is folded.
import { createElement } from 'react';
import { flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { ProgressPanel, scrollRowIntoView } from './FlowParts';
import type { FlowProgressCopy } from './types';

const t = translator([ko as Record<string, string>]);
const services = { bridge: { call: () => Promise.resolve(null) }, store: {}, t } as unknown as AppServices;

function progress(extra: Partial<FlowProgressCopy> = {}): FlowProgressCopy {
  return {
    title: '진행 상황', heading: '요청 1', request: '배포해 줘', stateWord: '완료', status: 'completed', count: '1/1',
    rows: [{ index: 0, nodeId: 'n', text: '1. 빌드', state: 'done', startedAt: 0, endedAt: 5_000 }], hidden: 0, running: false,
    requestNodeId: 'r', requestHelp: '이 요청으로 이동', ...extra,
  };
}

const render = (copy: FlowProgressCopy, paneId = 'p') =>
  renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(ProgressPanel, { paneId, progress: copy, onReveal: () => {} })));

describe('the progress panel lists the background work', () => {
  const background: FlowProgressCopy['background'] = [
    { id: 'wait', text: 'Wait for the deploy', agent: false, state: 'current', startedAt: Date.now() - 3_000 },
    { id: 'review', text: 'Review the diff', agent: true, state: 'failed', startedAt: 4_000, endedAt: 12_000 },
    { id: 'build', text: 'Build the app', agent: false, state: 'done', startedAt: 2_000, endedAt: 9_000 },
  ];

  it('draws its heading with running/total and a line per piece of work under the steps', () => {
    const html = render(progress({ background, backgroundHidden: 2 }));
    expect(html).toContain('data-testid="mighty-progress-background"');
    expect(html).toContain('>백그라운드<');
    // One of the three lines runs; two more are left out of the lines but counted.
    expect(html).toContain('data-testid="mighty-progress-background-count">1/5<');
    expect(html.indexOf('mighty-progress-row-0')).toBeLessThan(html.indexOf('mighty-progress-background'));
    expect(html.indexOf('mighty-progress-background-wait')).toBeLessThan(html.indexOf('mighty-progress-background-review'));
    expect(html.indexOf('mighty-progress-background-review')).toBeLessThan(html.indexOf('mighty-progress-background-build'));
    expect(html).toContain('flow-outline-row state-current');
    expect(html).toContain('flow-outline-row state-failed');
    expect(html).toContain('>Wait for the deploy<');
    // An ended one says how long it took.
    expect(html).toContain('>8초<');
    expect(html).toContain('data-testid="mighty-progress-background-more">외 2개<');
  });

  it('draws no section for a request without background work, and no count line when nothing is left out', () => {
    expect(render(progress())).not.toContain('mighty-progress-background');
    const html = render(progress({ background, backgroundHidden: 0 }));
    expect(html).toContain('>1/3<');
    expect(html).not.toContain('mighty-progress-background-more');
  });
});

describe('the progress panel shows every step and background line, scrolling', () => {
  it('draws all thirty steps in their own scrolling list, with no count line', () => {
    const rows = Array.from({ length: 30 }, (_, index) => ({
      index, nodeId: 'n' + index, text: `${index + 1}. 단계`, state: index < 20 ? 'done' : index === 20 ? 'current' : 'pending', startedAt: 0,
    })) as FlowProgressCopy['rows'];
    const html = render(progress({ rows, count: '20/30' }));
    expect(html).toContain('data-testid="mighty-progress-rows"');
    for (const index of [0, 20, 29]) expect(html).toContain(`data-testid="mighty-progress-row-${index}"`);
    expect(html).not.toContain('mighty-progress-more');
  });

  it('puts every background line in its own scrolling list under the heading', () => {
    const background = Array.from({ length: 9 }, (_, index) => ({ id: 't' + index, text: 'task ' + index, agent: false, state: 'current' as const, startedAt: 0 }));
    const html = render(progress({ background }));
    expect(html.indexOf('mighty-progress-background-count')).toBeLessThan(html.indexOf('mighty-progress-background-rows'));
    expect(html).toContain('data-testid="mighty-progress-background-t8"');
    expect(html).toContain('>9/9<');
  });

  it('scrolls only the list, and only when the row is out of sight', () => {
    const list = { offsetTop: 100, scrollTop: 0, clientHeight: 120 } as HTMLElement;
    const row = (index: number) => ({ offsetTop: 100 + index * 24, offsetHeight: 24 }) as HTMLElement;
    scrollRowIntoView(list, row(2));
    expect(list.scrollTop).toBe(0);
    scrollRowIntoView(list, row(20));
    expect(list.scrollTop).toBe(20 * 24 - 40);
    scrollRowIntoView(list, row(1));
    expect(list.scrollTop).toBe(0);
    scrollRowIntoView(null, row(1));
  });
});

describe('MC-127: the progress panel always says what is under way', () => {
  it('draws the now line under the request, also folded, with the running spark', () => {
    const copy = progress({ status: 'running', stateWord: '실행 중', running: true, now: { text: 'cargo test', startedAt: Date.now() - 2_000 } });
    const html = render(copy, 'now-open');
    expect(html).toContain('data-testid="mighty-progress-now"');
    expect(html).toContain('cargo test');
    expect(html).toContain('지금');
    expect(html).toContain('status-glyph tone-run');
    expect(html.indexOf('mighty-progress-request')).toBeLessThan(html.indexOf('mighty-progress-now'));
  });

  it('draws no now line without one, and a current step gets the running spark too', () => {
    const copy = progress({ status: 'running', running: true, rows: [{ index: 0, nodeId: 'n', text: '1. 빌드 중', state: 'current', startedAt: 0 }] });
    const html = render(copy, 'now-none');
    expect(html).not.toContain('mighty-progress-now');
    expect(html).toContain('status-glyph tone-run');
  });
});

describe('the progress panel\'s bar (MC-259 B)', () => {
  it('fills the finished share and the step under way, and draws nothing without a plan', () => {
    const rows: FlowProgressCopy['rows'] = [
      { index: 0, text: '1', state: 'done' }, { index: 1, text: '2', state: 'failed' },
      { index: 2, text: '3', state: 'current' }, { index: 3, text: '4', state: 'pending' },
    ];
    const html = render(progress({ rows }));
    expect(html).toContain('data-testid="mighty-progress-bar"');
    expect(html).toContain('<i class="done" style="width:50%"></i><i class="current" style="width:25%"></i>');
    expect(html.indexOf('mighty-progress-bar')).toBeLessThan(html.indexOf('mighty-progress-request'));
    expect(render(progress({ rows: [] }))).not.toContain('mighty-progress-bar');
  });
});

describe('progress activity groups', () => {
  it('shows completion on the closed milestone and the failed attempt only when expanded', () => {
    const container = document.createElement('div');
    const root = createRoot(container);
    const revealed: string[] = [];
    const copy = progress({ rows: [{
      index: 0, nodeId: 'lookup', text: '로그인 경로 확인', state: 'done', members: [
        { index: 0, nodeId: 'lookup', text: 'rg old_login', state: 'failed' },
        { index: 1, nodeId: 'read', text: 'cat login.rs', state: 'done' },
      ],
    }] });
    try {
      flushSync(() => root.render(createElement(ServicesContext.Provider, { value: services },
        createElement(ProgressPanel, { paneId: 'finished-attempt', progress: copy, onReveal: id => revealed.push(id) }))));
      const group = container.querySelector<HTMLButtonElement>('button[data-group]')!;
      expect(group.classList.contains('state-done')).toBe(true);
      expect(container.querySelector('.state-failed')).toBeNull();
      expect(container.textContent).toContain('1/1');
      flushSync(() => group.click());
      const failed = container.querySelector<HTMLButtonElement>('button[data-member].state-failed')!;
      expect(failed.textContent).toContain('rg old_login');
      failed.click();
      expect(revealed).toEqual(['lookup']);
      expect(group.classList.contains('state-done')).toBe(true);
      flushSync(() => group.click());
      expect(container.querySelector('.state-failed')).toBeNull();
    } finally {
      root.unmount();
    }
  });

  it('opens the original calls, reveals their cards and resets when the request changes', () => {
    const container = document.createElement('div');
    const root = createRoot(container);
    const rows: FlowProgressCopy['rows'] = [{
      index: 0, text: '세션 복구 조건 확인', state: 'current', members: [
        { index: 0, nodeId: 'a', text: 'cat a', state: 'done' },
        { index: 1, nodeId: 'b', text: 'head b', state: 'current' },
      ],
    }];
    const revealed: string[] = [];
    const show = (requestNodeId: string) => flushSync(() => root.render(createElement(ServicesContext.Provider,
      { value: services }, createElement(ProgressPanel, {
        paneId: 'group-test', progress: progress({ rows, requestNodeId }), onReveal: id => revealed.push(id),
      }))));
    const header = () => container.querySelector<HTMLButtonElement>('[data-group]');
    try {
      show('one');
      expect(header()?.classList.contains('state-current')).toBe(true);
      flushSync(() => header()?.click());
      expect(header()?.getAttribute('aria-expanded')).toBe('true');
      container.querySelector<HTMLButtonElement>('[title="head b"]')?.click();
      expect(revealed).toEqual(['b']);
      show('two');
      expect(header()?.getAttribute('aria-expanded')).toBe('false');
      expect(container.textContent).not.toContain('head b');
    } finally {
      root.unmount();
    }
  });

  it('keeps an open step open while calls of its request arrive, even when its index moves (MC-336)', () => {
    const container = document.createElement('div');
    const root = createRoot(container);
    // A long request's open step: its first call's index moves when the request's oldest calls are let go; its card does not.
    const rows = (index: number, members: number): FlowProgressCopy['rows'] => [
      { index: 0, nodeId: 'first', text: '로그인 흐름 파악', state: 'done', members: [{ index: 0, nodeId: 'first', text: '1. 명령 · rg login', state: 'done' }] },
      {
        index, nodeId: 'tests', text: '재로그인 테스트 검증', state: 'current',
        members: Array.from({ length: members }, (_, n) => ({ index: index + n, nodeId: 'm' + n, text: `${index + n + 1}. 명령 · cargo test`, state: 'done' as const })),
      },
    ];
    const show = (copy: FlowProgressCopy['rows']) => flushSync(() => root.render(createElement(ServicesContext.Provider,
      { value: services }, createElement(ProgressPanel, { paneId: 'moving-index', progress: progress({ rows: copy, running: true }), onReveal: () => {} }))));
    const header = () => [...container.querySelectorAll<HTMLButtonElement>('[data-group]')].find(b => b.textContent?.includes('재로그인 테스트 검증'));
    try {
      show(rows(98, 2));
      flushSync(() => header()?.click());
      expect(header()?.getAttribute('aria-expanded')).toBe('true');
      show(rows(97, 3));
      expect(header()?.getAttribute('aria-expanded')).toBe('true');
      expect(container.textContent).toContain('100. 명령 · cargo test');
    } finally {
      root.unmount();
    }
  });

  it('uses the shared milestone state, count and bar while hiding the underlying commands', () => {
    const rows: FlowProgressCopy['rows'] = [
      { index: 0, text: '세션 복구 조건 확인', state: 'failed', members: [
        { index: 0, text: 'rg one', state: 'done' }, { index: 1, text: 'grep two', state: 'failed' },
      ] },
      { index: 2, text: '검토 계획', state: 'current' },
      { index: 3, text: '재로그인 검증', state: 'done', members: [{ index: 3, text: 'npm test', state: 'done' }] },
    ];
    const html = render(progress({ rows, count: '1/3' }));
    expect(html).toContain('세션 복구 조건 확인');
    expect(html).toContain('state-failed');
    expect(html).not.toContain('rg one');
    expect(html).toContain('검토 계획');
    expect(html).not.toContain('npm test');
    expect(html).toContain('>1/3<');
    expect(html).toContain('data-testid="mighty-progress-row-2"');
    expect(html.match(/data-group=/g)).toHaveLength(2);
  });
});

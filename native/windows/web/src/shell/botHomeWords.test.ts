import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotHomeView, type BotHomeActions } from './BotHome';
import type { BotHomeModel, RunState } from './botHomeRules';

const t = translator([en]);
const none = () => {};
const actions: BotHomeActions = {
  onRun: none, onTurn: none, onEnable: none, onDecide: none, onMute: none, onSleep: none, onResume: none, onSettings: none, onOpenPane: none, onOpenUrl: none, onClose: none,
};
const home = (state: RunState): BotHomeModel => ({
  pane: 'p', handle: 'kong', title: 'kong', agent: 'Claude Code', permission: 'Ask', wide: false, asleep: false, muted: false, paused: false, spent: 0, approvals: [], runs: [],
  jobs: [{ key: 'k', name: 'standup', kind: 'Schedule', schedule: true, what: '@daily', enabled: true, own: true, runnable: true, last: { state, at: new Date(2026, 10, 29, 9, 0).toISOString() } }],
});

describe("a job's last run in the bot home (MC-144)", () => {
  it('is said in words, not by a color alone', () => {
    const words: Record<RunState, string> = { running: 'running', blocked: 'blocked', done: 'done', failed: 'failed', stopped: 'stopped', skipped: 'skipped' };
    for (const state of Object.keys(words) as RunState[]) {
      const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices },
        createElement(BotHomeView, { home: home(state), note: null, busy: null, actions })));
      const dot = /<span class="tone-dot [^>]*>/.exec(html)?.[0] ?? '';
      const word = (en as Record<string, string>)['automation.state.' + state] ?? '';
      expect(word.length).toBeGreaterThan(0);
      expect(dot).toContain('role="img"');
      expect(dot).toContain(`aria-label="Last run: ${word}`);
      expect(dot).toContain(`title="Last run: ${word}`);
    }
  });
});

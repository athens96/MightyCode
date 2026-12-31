// MC-577: 봇 현황: a job said in words (조건 → 거르기 → 하는 일 → 끝나면), how it stands, today's line, and what the page draws and asks.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { BotBoardView, type BotBoardActions } from './BotBoard';
import {
  afterWords, botsToAsk, byBot, byKind, calledBots, checksWords, dayPart, doNote, doWords, filterWords, followers, gist, headWords, historyWords, isBoard, legend, missing,
  pastWords, promptWords, runTold, spentToday, standing, stripPoints, unusedKinds, whenDetail, whenTitle, whoWords,
  type BoardBot, type BoardJob, type BoardModel, type BoardRun, type BoardSource,
} from './botBoardRules';
import { soonestRun } from './botTab';
import type { SidebarBot } from './types';

const t = translator([ko, en]);
const now = new Date(2026, 11, 30, 21, 58);
const at = (hour: number, minute = 0, day = 30) => new Date(2026, 11, day, hour, minute).toISOString();
const run = (state: BoardRun['state'], hour: number, status?: NonNullable<BoardRun['report']>['status']): BoardRun => ({
  id: `${state}-${hour}`, state, at: at(hour), ...(status ? { report: { id: 'r' + hour, status, summary: `요약 ${hour}` } } : {}),
});
const bot = (handle: string, more: Partial<BoardBot> = {}): BoardBot => ({ pane: 'p-' + handle, handle, asleep: false, muted: false, ...more });
const job = (key: string, more: Partial<BoardJob> = {}): BoardJob => ({
  key, name: key, kind: 'schedule', workspace: 'w', enabled: true, own: true, runnable: true, target: { kind: 'bot', handle: '레이더', pane: 'p-레이더' }, do: 'ask',
  prompt: '새 소식을 찾아 줘.', runs: [], when: { at: '0 7 * * *', catchUp: 'once' }, ...more,
});
const trigger = (on: BoardSource, more: Partial<BoardJob> = {}): BoardJob => job('t', { kind: on.type as BoardJob['kind'], when: undefined, on, ...more });
const board = (more: Partial<BoardModel> = {}): BoardModel => ({
  paused: false, wake: { supported: true, on: false }, listening: true, bots: [bot('레이더')], jobs: [], approvals: [], today: [], ...more,
});

describe('what a job waits for', () => {
  it('is a sentence for a schedule and for every kind of trigger', () => {
    expect(whenTitle(job('a'), t)).toMatch(/7:00/);
    const said = (on: BoardSource) => whenTitle({ on }, t);
    expect(said({ type: 'event', name: 'release.done' })).toBe('릴리스가 끝나면');
    expect(said({ type: 'event', name: 'loop.merged' })).toBe('루프가 병합되면');
    expect(said({ type: 'event', name: 'my.event' })).toContain('my.event');
    expect(said({ type: 'linear', states: ['Todo', 'Doing'] })).toBe('Linear 이슈가 Todo, Doing 상태가 되면');
    expect(said({ type: 'linear' })).toBe('Linear 이슈가 바뀌면');
    expect(said({ type: 'webhook', preset: 'github' })).toBe('GitHub 웹훅이 오면');
    expect(said({ type: 'webhook' })).toBe('웹훅이 오면');
    expect(said({ type: 'standing' })).toBe('점검 명령의 결과가 바뀌면');
    expect(said({ type: 'mcp', server: 's', tool: 'list' })).toBe('s의 list 결과가 바뀌면');
    expect(said({ type: 'folder', path: '/Users/me/받은 파일/' })).toContain('받은 파일');
    expect(said({ type: 'web', url: 'https://www.example.test/news/' })).toContain('example.test/news');
    expect(said({ type: 'bot', bot: '@레이더' })).toContain('@레이더');
    expect(said({ type: 'bot', bot: '*' })).not.toContain('*');
    expect(said({ type: 'github', events: ['pull_request.opened', 'unknown.thing'] })).toContain('unknown.thing');
  });

  it('says the name, the place and how often it looks under it', () => {
    expect(whenDetail(trigger({ type: 'web', url: 'https://a.test', everyMinutes: 60 }, { name: '소식' }), t)).toBe('소식 · 1시간마다 확인');
    expect(whenDetail(trigger({ type: 'github', repo: 'me/repo', everyMinutes: 15 }, { name: 'PR' }), t)).toBe('PR · me/repo · 15분마다 확인');
    expect(whenDetail(trigger({ type: 'event', name: 'release.done' }, { name: '배포 뒤' }), t)).toBe('배포 뒤 · release.done');
    expect(checksWords(180, t)).toBe('3시간마다 확인');
    expect(checksWords(undefined, t)).toBe('');
  });
});

describe('what it lets through', () => {
  const off = { supported: true, on: false };
  it('a schedule says what becomes of a time the app was closed at', () => {
    expect(filterWords(job('a'), off, t)).toEqual(['그때 앱이 꺼져 있었으면 다음에 켤 때 한 번']);
    expect(filterWords(job('a', { when: { at: '0 7 * * *', catchUp: 'skip' } }), off, t)).toEqual(['그때 앱이 꺼져 있었으면 건너뜀']);
    expect(filterWords(job('a', { when: { at: '0 7 * * *', catchUp: 'skip', precheck: 'test -n 1' } }), { supported: true, on: true }, t))
      .toEqual(['사전 점검 명령이 할 일이 있다고 할 때만', '앱이 꺼져 있어도 제때 실행']);
  });

  it('a trigger says its files, words, limits and approval, and nothing when it has none', () => {
    expect(filterWords(trigger({ type: 'event', name: 'release.done' }), off, t)).toEqual([]);
    const words = filterWords(trigger({ type: 'folder', patterns: ['*.pdf'], keywords: ['AI', '로봇'] }, {
      approves: true, policy: { dailyCap: 3, cooldownMinutes: 10, concurrency: 1, maxRuns: 5, until: '2027-01-01', oncePer: 'subject' },
    }), off, t);
    expect(words).toContain('*.pdf 파일만');
    expect(words).toContain('AI, 로봇 중 하나가 든 글만');
    expect(words).toContain('하루 3번까지');
    expect(words).toContain('한 번 실행하면 10분 쉼');
    expect(words).toContain('모두 5번까지');
    expect(words).toHaveLength(9);
  });
});

describe('what it does', () => {
  it("is the request's first sentence without its Markdown", () => {
    expect(gist('# 할 일\n\n- **새 소식**을 `웹`에서 찾아 정리해 줘. 그리고 끝내.')).toBe('새 소식을 웹에서 찾아 정리해 줘');
    expect(gist('안녕!\n오늘의 할 일을 알려 줘.')).toBe('안녕! 오늘의 할 일을 알려 줘');
    expect(gist('# 할 일')).toBe('할 일');
    expect(gist('')).toBe('');
  });
  it('shows the whole request without the marks, a path as it is', () => {
    expect(promptWords('# 할 일\n\n\n- **새 소식**을 `웹`에서 찾아 줘\n1. src/**/*.ts 와 docs/**/*.md 를 봐')).toBe('할 일\n\n- 새 소식을 웹에서 찾아 줘\n1. src/**/*.ts 와 docs/**/*.md 를 봐');
  });
  it('is the command or the event itself for the ones that ask nobody', () => {
    expect(doWords(job('a', { do: 'run', with: { command: 'npm test' } }), t)).toContain('npm test');
    expect(doWords(job('a', { prompt: '', steps: ['하나', '둘'] }), t)).toBe('2단계로 나눠 실행');
    expect(doNote(job('a', { steps: ['하나', '둘'] }), t)).toBe('2단계로 나눠 실행');
    expect(doNote(job('a'), t)).toBe('');
  });
  it('says who works', () => {
    expect(whoWords({ kind: 'bot', handle: '레이더', pane: null }, t)).toBe('@레이더');
    expect(whoWords({ kind: 'new', agent: 'Claude Code', worktree: true }, t)).toBe('새 워크트리 · Claude Code');
    expect(whoWords({ kind: 'pane', title: '리뷰' }, t)).toBe('‘리뷰’ 창');
  });
});

describe('what follows', () => {
  const after = trigger({ type: 'bot', bot: '레이더' }, { key: 'after', name: '정리', target: { kind: 'bot', handle: '정찰병', pane: 'p-정찰병' } });
  const any = trigger({ type: 'bot', bot: '@*' }, { key: 'any', name: '무엇이든', target: { kind: 'bot', handle: '정찰병', pane: 'p-정찰병' } });
  const heard = trigger({ type: 'event', name: 'news.*' }, { key: 'heard', name: '들음' });
  it('names the jobs its end starts, not the turned-off ones or itself', () => {
    expect(followers(job('a'), [job('a'), after, any, heard]).map((j) => j.key)).toEqual(['after', 'any']);
    expect(followers(job('a'), [{ ...after, enabled: false }])).toEqual([]);
    expect(followers(job('a', { do: 'emit', with: { event: 'news.found' } }), [after, heard]).map((j) => j.key)).toEqual(['heard']);
  });
  it('goes by the rule the host wakes them by: names without case, and never the bot itself', () => {
    const kong = job('a', { target: { kind: 'bot', handle: 'Kong', pane: 'p' } });
    expect(followers(kong, [{ ...after, on: { type: 'bot', bot: '@kong' } }]).map((j) => j.key)).toEqual(['after']);
    expect(followers(kong, [{ ...any, target: { kind: 'bot', handle: 'kong', pane: 'p' } }])).toEqual([]);
    expect(followers(kong, [{ ...any, target: { kind: 'new', agent: 'Codex' } }]).map((j) => j.key)).toEqual(['any']);
  });
  it('says the report, the next bot and the last report', () => {
    const model = board({ jobs: [job('a', { runs: [run('done', 7, 'ok')] }), after] });
    expect(afterWords(model.jobs[0]!, model, t)).toEqual(['알림 함에 보고하고, 새 소식이 없으면 조용히 끝냄', '이어서 @정찰병: 정리', '마지막 보고: 요약 7']);
    expect(afterWords(job('a'), board({ bots: [bot('레이더', { muted: true })] }), t)[0]).toBe('알림 없이 알림 함에만 남김 (알림 끔)');
    expect(afterWords(job('a', { target: { kind: 'bot', handle: '없음', pane: null } }), board(), t)).toEqual(['봇이 없어 실행되지 않음']);
    expect(afterWords(job('a', { target: { kind: 'new', agent: 'Codex' } }), board(), t)).toEqual(['실행 기록에 결과를 남김']);
  });
});

describe('how it stands', () => {
  const gone = job('a', { target: { kind: 'bot', handle: '아롱이', pane: null } });
  it('says what holds it before how it last went', () => {
    const say = (one: BoardJob, more: Partial<BoardModel> = {}) => standing(one, board({ jobs: [one], ...more }), t, now);
    expect(say(job('a', { runs: [run('running', 21)] }))).toMatchObject({ running: true, sub: '오늘 21:00' });
    expect(say(job('a'), { approvals: [{ id: 'x', key: 'a', name: 'a', what: 'run', at: at(20) }] }).words).toBe('승인을 기다리는 중');
    expect(say(job('a', { enabled: false, runs: [run('done', 7)] })).dot).toBe('dot-off');
    expect(say(gone)).toMatchObject({ bad: true, dot: 'dot-err', words: '봇이 없어 실행 못 함', sub: '다른 봇에 맡기거나 지우세요' });
    expect(say({ ...gone, own: false }).sub).toBe('');
    expect(say({ ...gone, enabled: false }).bad).toBeUndefined();
    expect(say(job('a', { why: '쉬는 중' })).words).toBe('쉬는 중');
    expect(say(trigger({ type: 'webhook' }), { listening: false })).toMatchObject({ words: '웹훅을 받지 않는 중', sub: '설정에서 ‘웹훅 받기’를 켜세요' });
    expect(say(job('a'), { bots: [bot('레이더', { asleep: true })] }).words).toBe(t('bot.sidebar.asleep'));
    expect(say(job('a')).words).toBe('아직 실행 안 함');
  });
  it('else says how the last run went and when the next one is', () => {
    const last = standing(job('a', { runs: [run('done', 7, 'report')], next: at(7, 0, 31) }), board(), t, now);
    expect(last.words).toBe('보고함 · 오늘 07:00');
    expect(last.sub).toContain('07:00');
    expect(runTold(run('done', 7, 'needs'), t)).toEqual({ dot: 'dot-wait', words: '내 확인 필요' });
    expect(runTold(run('failed', 7), t).words).toBe(t('automation.state.failed'));
  });
  it('counts the last runs by how each ended', () => {
    expect(historyWords([run('done', 1), run('done', 2), run('skipped', 3)], t)).toBe('최근 3번: 완료 2 · 건너뜀 1');
    expect(historyWords([], t)).toBe('아직 실행 안 함');
  });
  it('says a past day by its name, an older one by its date', () => {
    expect(pastWords(at(9), t, now)).toBe('오늘 09:00');
    expect(pastWords(at(9, 0, 29), t, now)).toContain('어제');
    expect(pastWords(at(9, 0, 20), t, now)).toBe('12-20 09:00');
    expect(pastWords('?', t, now)).toBe('');
  });
});

describe('the kinds and the bots', () => {
  const jobs = [
    job('a'), job('b', { enabled: false }), trigger({ type: 'event', name: 'release.done' }, { key: 'c', target: { kind: 'bot', handle: '아롱이', pane: null } }),
    trigger({ type: 'web' }, { key: 'd', target: { kind: 'new', agent: 'Codex' } }),
  ];
  const model = board({ jobs, bots: [bot('레이더', { spent: 0.4, budget: 1 }), bot('비서'), bot('쿠키')] });
  it('groups the jobs by what starts them, the empty kinds left out', () => {
    expect(byKind(model, t).map((s) => [s.title, s.jobs.length])).toEqual([['시간이 되면', 2], ['알림이 오면', 1], ['확인해서 바뀌었으면', 1]]);
    expect(byKind(model, t)[0]!.note).toContain('2개 중 1개 꺼짐');
    expect(unusedKinds(jobs)).toEqual(['github', 'webhook', 'standing', 'mcp', 'folder', 'bot']);
  });
  it('groups them by who works, saying a bot that is gone and the money spent', () => {
    const sections = byBot(model, t);
    expect(sections.map((s) => s.title)).toEqual(['@레이더', '@아롱이', '새 창 · Codex']);
    expect(sections[0]!.note).toContain('$0.40');
    expect(sections[1]).toMatchObject({ gone: true, note: '1개 · 이 이름의 봇이 없음' });
  });
  it('tells the bots a person calls from the ones a loop made', () => {
    const { called, loops } = calledBots(model, new Set(['p-쿠키']));
    expect(called.map((b) => b.handle)).toEqual(['비서']);
    expect(loops.map((b) => b.handle)).toEqual(['쿠키']);
    expect(botsToAsk(model, new Set(['p-쿠키'])).map((b) => b.handle)).toEqual(['레이더', '비서']);
    expect(missing(jobs[2]!)).toBe(true);
    expect(missing(jobs[3]!)).toBe(false);
  });
  it('says the money only where some was spent or a budget is set', () => {
    expect(spentToday({}, t)).toBe('');
    expect(spentToday({ spent: 0, budget: 2 }, t)).toContain('$2.00');
  });
  it('sums the page up, the soonest run last', () => {
    const words = headWords({ ...model, jobs: [job('a', { next: at(9, 0, 31) }), job('b', { next: at(7, 0, 31) })], today: [{ ...run('done', 7), job: 'a' }] }, t, now);
    expect(words).toContain('봇 3개 · 켜진 조건 2개 · 오늘 1번 실행');
    expect(words).toContain('07:00');
  });
  it('the sidebar says the soonest run of a bot awake', () => {
    const row = (nextRun: string | undefined, asleep = false) => ({ id: 'p', handle: 'h', asleep, nextRun }) as unknown as SidebarBot;
    expect(soonestRun([row(at(9, 0, 31)), row(at(7, 0, 31)), row(at(6, 0, 31), true), row(undefined)])).toBe(at(7, 0, 31));
    expect(soonestRun([])).toBeUndefined();
  });
  it('takes only what looks like the model', () => {
    expect(isBoard(model)).toBe(true);
    expect(isBoard({ error: 'x' })).toBe(false);
    expect(isBoard(null)).toBe(false);
  });
});

describe("today's line", () => {
  it('stands the runs of the same time beside each other and counts the ones over', () => {
    const today = [0, 1, 2, 3, 4].map((n) => ({ ...run('done', 7), id: 'x' + n, job: 'a' }));
    const points = stripPoints(board({ jobs: [job('a', { next: at(23) }), job('b', { next: at(7, 0, 31) })], today }), t, now);
    expect(points.filter((p) => !p.next).map((p) => p.shift)).toEqual([0, 1, 2]);
    expect(points[2]!.title).toContain('외 2번');
    expect(points.filter((p) => p.next).map((p) => p.job)).toEqual(['a']);
    expect(dayPart(new Date(2026, 11, 30, 12))).toBe(50);
    expect(legend(points)).toHaveLength(2);
  });
});

describe('the page', () => {
  const none = () => {};
  const actions: BotBoardActions = { onRun: none, onTurn: none, onEdit: none, onGive: none, onRemove: none, onDecide: none, onApprovals: none, onResume: none, onWake: none, onAdd: none, onBot: none };
  const draw = (model: BoardModel, more: { grouping?: 'kind' | 'bot'; open?: ReadonlySet<string> | null } = {}) => renderToStaticMarkup(
    createElement(ServicesContext.Provider, { value: { t, store: new Store(), bridge: { call: () => Promise.resolve(null) } } as unknown as AppServices },
      createElement(BotBoardView, { board: model, now, grouping: more.grouping ?? 'kind', onGrouping: none, open: more.open ?? null, onOpen: none, busy: null, note: null, loopBots: new Set<string>(), actions })));
  const count = (html: string, id: string) => html.split(`data-testid="${id}"`).length - 1;

  it('draws each job once, the first one opened, and its switch by its name', () => {
    const html = draw(board({ jobs: [job('아침 소식'), job('저녁 소식', { enabled: false })] }));
    expect(count(html, 'bot-board-row')).toBe(2);
    expect(count(html, 'bot-board-how')).toBe(1);
    expect(html).toMatch(/role="switch" aria-checked="true" aria-label="아침 소식"/);
    expect(html).toMatch(/role="switch" aria-checked="false" aria-label="저녁 소식"/);
    expect(count(draw(board({ jobs: [job('a')] }), { open: new Set() }), 'bot-board-how')).toBe(0);
  });

  it('asks about a bot that is gone, an approval, a pause and the closed app only when there is one', () => {
    const calm = draw(board({ jobs: [job('a')], wake: { supported: true, on: true } }));
    for (const id of ['bot-board-gone', 'bot-board-approval', 'bot-board-paused', 'bot-board-wake', 'bot-board-approvals']) expect(count(calm, id)).toBe(0);
    const gone = job('b', { target: { kind: 'bot', handle: '아롱이', pane: null } });
    const pressing = draw(board({
      paused: true, jobs: [gone, { ...gone, key: 'c', enabled: false }, { ...gone, key: 'd', own: false }],
      approvals: [1, 2, 3, 4, 5].map((n) => ({ id: 'a' + n, key: 'b', name: '배포', what: '/release', at: at(20) })),
    }));
    expect(count(pressing, 'bot-board-gone')).toBe(1);
    expect(count(pressing, 'bot-board-approval')).toBe(3);
    expect(pressing).toContain('외 2개 보기');
    expect(count(pressing, 'bot-board-paused')).toBe(1);
    expect(count(pressing, 'bot-board-wake')).toBe(1);
    // A paused computer runs nothing on a yes, so only the no is left to press.
    expect(pressing).toMatch(/btn primary" disabled=""[^>]*>실행</);
  });

  it('leaves a job written in a file to its file: no edit, a switch that cannot be turned', () => {
    const html = draw(board({ jobs: [job('a', { own: false })] }));
    expect(count(html, 'bot-board-edit')).toBe(0);
    expect(html).toMatch(/class="bot-board-switch" disabled=""/);
    expect(html).toContain('.mighty.yaml');
  });

  it('says so when there is no condition, and still lists the bots and the kinds to start with', () => {
    const html = draw(board({ bots: [bot('레이더'), bot('비서')] }));
    expect(count(html, 'bot-board-empty')).toBe(1);
    expect(count(html, 'bot-board-today')).toBe(0);
    expect(count(html, 'bot-board-called')).toBe(1);
    expect(count(html, 'bot-board-unused')).toBe(1);
  });

  it('groups by bot too', () => {
    const html = draw(board({ jobs: [job('a'), job('b')] }), { grouping: 'bot' });
    expect(count(html, 'bot-board-section')).toBe(1);
    expect(html).toContain('<h2 class="">@레이더</h2>');
  });
});

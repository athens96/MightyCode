// MC-578: 다음 루프 개선 on the phone: what is read from the computer, the card that asks, and the saved points when a loop starts.
import { createElement } from 'react';
import { Switch, TextInput } from 'react-native';
import TestRenderer, { act, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import { createClient, type MobileClient, type RelayChannel } from '@/api/client';
import type { MobileLoop } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';
import { parseLoop, parseLoopDraft, pointFactWords } from '@/lib/loops';

let mockParams: Record<string, string> = {};
let mockClient: Partial<MobileClient> | undefined;
let mockCapabilities: string[] = [];

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));
jest.mock('expo-clipboard', () => ({ setStringAsync: jest.fn(async () => true) }));
jest.mock('expo-router', () => ({
  Stack: Object.assign(() => null, { Screen: () => null }),
  router: { push: jest.fn(), replace: jest.fn(), back: jest.fn(), canGoBack: () => true },
  useLocalSearchParams: () => mockParams,
}));
jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));
jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: () => mockCapabilities,
  useRunsAntigravity: () => true,
}));
jest.mock('@/hooks/use-now', () => ({ useNow: () => Date.parse('2026-12-31T10:30:00Z') }));
jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/components/merge-checks-sheet', () => ({ MergeChecksSheet: () => null }));
jest.mock('@/store/live', () => ({ ...jest.requireActual('@/store/live'), useHostClient: () => mockClient }));

import { LoopPointCard } from '@/components/loop-point';
import { Button } from '@/components/ui';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useLoopsStore } from '@/store/loops';
import LoopDetailScreen from '../../app/host/[hostId]/loop/[loopId]';
import LoopCreateScreen from '../../app/host/[hostId]/loop/create';

const POINT = {
  at: '2026-12-31T10:00:00Z',
  state: 'proposed',
  situation: 'When a test needs a port',
  action: 'Ask the system for a free one',
  agent: 'codex',
  evidence: [
    { kind: 'criterion', n: 1, criterion: 'c1', text: 'Tests pass', times: 2 },
    { kind: 'judge', n: 1, text: 'the port was taken' },
    { kind: 'improvement', n: 2, text: 'security' },
    'not a fact',
  ],
};
const RAW = {
  id: 'loop-t',
  paneId: 'pane-1',
  workspaceId: 'ws-1',
  workspace: 'MightyCode',
  title: 'Tidy the ports',
  goal: 'Tidy the ports',
  state: 'passed',
  stopReason: 'passed',
  phase: 'done',
  criteria: [],
  limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
  iterations: [],
  costUsd: 0.4,
  startedAt: '2026-12-31T09:50:00Z',
  finishedAt: '2026-12-31T10:00:00Z',
  nextLoopPoint: POINT,
  usedPoints: [{ id: 'e0', text: 'When the build breaks\n→ read the log first' }, { id: 'e1' }],
};
const loopWith = (over: Record<string, unknown> = {}): MobileLoop => parseLoop({ ...RAW, ...over })!;

const textOf = (node: ReactTestInstance): string =>
  node.children.map((child) => (typeof child === 'string' ? child : textOf(child))).join('');
const buttons = (renderer: ReactTestRenderer, label: string) =>
  renderer.root.findAllByType(Button).filter((button) => button.props.label === t(label));
const input = (renderer: ReactTestRenderer, testID: string) => renderer.root.findAllByType(TextInput).find((node) => node.props.testID === testID)!;

const mounted: ReactTestRenderer[] = [];
async function render(element: Parameters<typeof TestRenderer.create>[0]): Promise<ReactTestRenderer> {
  let renderer!: ReactTestRenderer;
  await act(async () => {
    renderer = TestRenderer.create(element);
  });
  mounted.push(renderer);
  return renderer;
}

beforeAll(() => resetLanguage('ko'));
afterAll(() => resetLanguage());
beforeEach(() => {
  mockClient = undefined;
  mockCapabilities = ['loops', 'loopControl', 'loopProposals', 'loopImprove'];
  useLoopsStore.setState({ hosts: {} });
  useHostsStore.setState({
    hosts: [
      {
        id: 'h-t',
        name: 'MacBook',
        serverId: 'a'.repeat(64),
        relayUrl: 'wss://relay.example.invalid',
        hostPublicKeyB64: 'AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8',
        hostId: 'host-1',
        appVersion: '0.9.1',
        pairedAt: '2026-12-01T00:00:00.000Z',
      },
    ],
    loaded: true,
  });
  useLiveStore.setState({
    states: {
      'h-t': {
        protocol: 1,
        revision: 1,
        loopsRevision: 1,
        hostName: 'MacBook',
        workspaces: [{ id: 'ws-1', name: 'MightyCode', path: '/repo' }],
        sessions: [],
      },
    },
  });
});
afterEach(() => {
  act(() => {
    for (const renderer of mounted.splice(0)) renderer.unmount();
  });
});

describe('a point as the phone reads it', () => {
  it('keeps one that waits or is saved, with its evidence in words', () => {
    const { nextLoopPoint: point, usedPoints } = loopWith();
    expect(point).toMatchObject({ state: 'proposed', situation: POINT.situation, action: POINT.action, agent: 'codex' });
    expect(point!.evidence.map((fact) => pointFactWords(fact, t))).toEqual([
      '1번째 턴 · Tests pass 실패 (모두 2번)',
      '독립 판정 1 · the port was taken',
      `통과 후 개선 2 · ${t('loop.ui.lens.security')} 되돌림`,
    ]);
    expect(usedPoints).toEqual([{ id: 'e0', text: RAW.usedPoints[0]!.text }]);
    expect(loopWith({ nextLoopPoint: { ...POINT, state: 'saved' } }).nextLoopPoint?.state).toBe('saved');
  });

  it.each([null, { ...POINT, state: 'dropped' }, { ...POINT, state: 'nothing' }, { ...POINT, action: '' }])('leaves out %j', (nextLoopPoint) => {
    expect(loopWith({ nextLoopPoint }).nextLoopPoint).toBeUndefined();
  });

  it('reads the saved points a draft names', () => {
    expect(parseLoopDraft({ usedPoints: RAW.usedPoints }).usedPoints).toHaveLength(1);
    expect(parseLoopDraft({})).not.toHaveProperty('usedPoints');
  });
});

describe('the card that asks', () => {
  const show = (loop: MobileLoop, answer: Parameters<typeof LoopPointCard>[0]['answer'] = null) =>
    render(createElement(LoopPointCard, { loop, disabled: false, answer }));

  it('saves the point as the person left it', async () => {
    const answer = jest.fn(async () => undefined);
    const renderer = await show(loopWith(), answer);
    expect(textOf(renderer.root)).toContain(POINT.action);
    await act(async () => buttons(renderer, 'loop.ui.point.edit')[0]!.props.onPress());
    await act(async () => input(renderer, 'loop-point-action').props.onChangeText('  '));
    expect(buttons(renderer, 'loop.ui.point.save')[0]!.props.disabled).toBe(true);
    await act(async () => input(renderer, 'loop-point-action').props.onChangeText(' Use port 0 '));
    await act(async () => buttons(renderer, 'loop.ui.point.save')[0]!.props.onPress());
    expect(answer.mock.calls).toEqual([[{ save: true, situation: POINT.situation, action: 'Use port 0' }]]);
  });

  it('drops it, takes one press at a time, and says what went wrong', async () => {
    let fail!: (why: Error) => void;
    const answer = jest.fn(() => new Promise<void>((_, reject) => (fail = reject)));
    const renderer = await show(loopWith(), answer);
    await act(async () => buttons(renderer, 'loop.ui.point.drop')[0]!.props.onPress());
    await act(async () => buttons(renderer, 'loop.ui.point.save')[0]!.props.onPress());
    expect(answer.mock.calls).toEqual([[{ save: false }]]);
    await act(async () => fail(new Error('computer is away')));
    expect(textOf(renderer.root)).toContain('computer is away');
    expect(buttons(renderer, 'loop.ui.point.drop')[0]!.props.disabled).toBe(false);
  });

  it('asks nothing about a saved one, or without the right to answer', async () => {
    const saved = await show(loopWith({ nextLoopPoint: { ...POINT, state: 'saved' } }), async () => undefined);
    expect(textOf(saved.root)).toContain(t('loop.ui.point.chip.saved'));
    expect(saved.root.findAllByType(Button)).toHaveLength(0);
    const reader = await show(loopWith());
    expect(textOf(reader.root)).toContain(POINT.situation);
    expect(reader.root.findAllByType(Button)).toHaveLength(0);
    expect((await show(loopWith({ nextLoopPoint: null, usedPoints: [] }))).toJSON()).toBeNull();
  });
});

describe('answering and choosing from the phone', () => {
  const showLoop = async (over: Record<string, unknown> = {}) => {
    useLoopsStore.getState().apply('h-t', { protocol: 1, enabled: true, loops: [loopWith(over)] }, 1);
    mockParams = { hostId: 'h-t', loopId: RAW.id };
    return render(createElement(LoopDetailScreen));
  };
  const reads = (now: () => Record<string, unknown>) => ({
    loops: jest.fn(async () => ({ protocol: 1, enabled: true, loops: [loopWith(now())] })),
    loopRounds: jest.fn(async () => ({ protocol: 1, rounds: {}, live: null })),
  });

  it('posts the word on a finished loop, and keeps the record that comes back', async () => {
    const calls: unknown[] = [];
    let now: Record<string, unknown> = {};
    const channel: RelayChannel = {
      request: (method, path, body) => {
        calls.push([method, path, body]);
        now = { nextLoopPoint: { ...POINT, state: 'saved' } };
        return Promise.resolve({ status: 200, body: { ...RAW, ...now } });
      },
      onNotify: () => () => undefined,
    };
    mockClient = { ...reads(() => now), loopPoint: createClient(channel).loopPoint };
    const renderer = await showLoop();
    await act(async () => buttons(renderer, 'loop.ui.point.save')[0]!.props.onPress());
    expect(calls).toEqual([['POST', '/m1/loops/loop-t/point', { save: true, situation: POINT.situation, action: POINT.action }]]);
    expect(useLoopsStore.getState().hosts['h-t']?.data?.loops[0]?.nextLoopPoint?.state).toBe('saved');
    expect(buttons(renderer, 'loop.ui.point.save')).toHaveLength(0);
  });

  it.each([
    ['an older computer', {}, ['loops', 'loopControl', 'loopProposals'], true],
    ['a loop that goes on', { state: 'running', stopReason: null, finishedAt: null }, ['loops', 'loopControl', 'loopImprove'], false],
    ['a loop of another computer', { readOnly: true, computer: 'Mac mini' }, ['loops', 'loopControl', 'loopImprove'], true],
  ])('offers no buttons for %s', async (_, over, capabilities, shown) => {
    mockCapabilities = capabilities as string[];
    mockClient = reads(() => over as Record<string, unknown>);
    const renderer = await showLoop(over as Record<string, unknown>);
    expect(textOf(renderer.root).includes(POINT.action)).toBe(shown);
    expect(buttons(renderer, 'loop.ui.point.save')).toHaveLength(0);
  });

  it.each([
    [['loops', 'loopControl', 'loopProposals', 'loopImprove'], true],
    [['loops', 'loopControl', 'loopProposals'], false],
  ])('starts a loop with %j', async (capabilities, offered) => {
    mockCapabilities = capabilities;
    mockParams = { hostId: 'h-t' };
    const loopStart = jest.fn(async (_payload: unknown) => loopWith({ id: 'loop-new' }));
    const check = { kind: 'command', command: 'npm test', cwd: null };
    mockClient = {
      loopDraft: jest.fn(async () => ({
        id: 'draft-1',
        workspaceId: 'ws-1',
        goal: '',
        criteria: [{ id: 'c1', text: 'Tests pass', check, level: 'L2', status: 'pending', evidence: null }],
        limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
        usedPoints: RAW.usedPoints,
      })),
      loopStart,
    } as never;
    const renderer = await render(createElement(LoopCreateScreen));
    const toggle = renderer.root.findAllByType(Switch).find((node) => node.props.testID === 'loop-create-use-points');
    expect([Boolean(toggle), Boolean(input(renderer, 'loop-create-rubric'))]).toEqual([offered, offered]);
    if (offered) {
      expect(textOf(renderer.root)).toContain('read the log first');
      await act(async () => toggle!.props.onValueChange(false));
      await act(async () => input(renderer, 'loop-create-rubric').props.onChangeText(' - easy to find '));
    }
    await act(async () => input(renderer, 'loop-create-goal').props.onChangeText('Tidy it'));
    await act(async () => buttons(renderer, 'loop.ui.create.start')[0]!.props.onPress());
    const sent = loopStart.mock.calls[0]?.[0] as Record<string, unknown>;
    expect(sent.usePoints).toBe(offered ? false : undefined);
    expect(sent.rubric).toBe(offered ? '- easy to find' : undefined);
    expect(sent).not.toHaveProperty('usedPoints');
  });
});

// MC-573: 개선 방향 제안 on the phone: what is read from the computer, the card that asks, and the choice when a loop starts.
import { createElement } from 'react';
import { Switch, Text } from 'react-native';
import TestRenderer, { act, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import { createClient, type MobileClient, type RelayChannel } from '@/api/client';
import type { MobileLoop } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';
import {
  DEFAULT_AFTER,
  addCustomCriterion,
  buildMobileLoopStartPayload,
  formFromDraft,
  improvementKey,
  improvementName,
  parseLoop,
  pauseGuideKey,
  pauseReasonWords,
  proposalChip,
  proposalStageWords,
  waitingProposals,
} from '@/lib/loops';

let mockParams: Record<string, string> = {};
let mockClient: Partial<MobileClient> | undefined;
let mockCapabilities: string[] = [];
const mockOpenURL = jest.fn(async (_url: string) => true);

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
jest.mock('@/hooks/use-now', () => ({ useNow: () => Date.parse('2026-12-30T10:30:00Z') }));
jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/components/merge-checks-sheet', () => ({ MergeChecksSheet: () => null }));
jest.mock('@/store/live', () => ({ ...jest.requireActual('@/store/live'), useHostClient: () => mockClient }));

import { LoopProposalsCard } from '@/components/loop-proposals';
import { Button } from '@/components/ui';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useLoopsStore } from '@/store/loops';
import LoopDetailScreen from '../../app/host/[hostId]/loop/[loopId]';
import LoopCreateScreen from '../../app/host/[hostId]/loop/create';

/** As the computer sends it: a paused loop with two directions to answer and one round behind it. */
const RAW = {
  id: 'loop-p',
  paneId: 'pane-1',
  workspaceId: 'ws-1',
  workspace: 'MightyCode',
  paneOpen: true,
  title: 'Tidy the agent screen',
  goal: 'Tidy the agent screen',
  state: 'paused',
  pauseReason: 'proposal',
  phase: 'improve',
  criteria: [],
  limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
  iterations: [],
  improvements: [
    { round: 1, lens: 'ux', proposal: 'p1', runId: 'r1', startedAt: '2026-12-30T10:00:00Z', outcome: 'kept' },
    { round: 1, lens: 'ux', proposal: 'p2', runId: 'r2', startedAt: '2026-12-30T10:05:00Z', outcome: 'kept' },
    { round: 1, lens: 'security', runId: 'r3', startedAt: '2026-12-30T10:06:00Z', outcome: 'kept' },
  ],
  costUsd: 0.4,
  startedAt: '2026-12-30T09:50:00Z',
  proposals: {
    autoAccept: false,
    items: [
      { id: 'p1', stage: 'direction', round: 0, title: 'One progress card', why: 'w', change: 'c', status: 'accepted' },
      { id: 'p2', stage: 'improve', round: 1, title: 'Two lines of input', why: 'w', change: 'c', status: 'accepted', auto: true },
      {
        id: 'p3',
        stage: 'improve',
        round: 2,
        title: 'Fold finished steps',
        why: 'The step in hand is what people look for',
        change: 'Finished steps start folded',
        others: ['A filter: one more thing to set'],
        sources: [
          { name: 'Copilot Mobile', url: 'https://example.test/mobile', lesson: 'shows the step in hand' },
          { name: 'Odd one', url: 'javascript:alert(1)', lesson: 'its address is no web page' },
          { lesson: 'has no name' },
        ],
        status: 'waiting',
      },
      { id: 'p4', stage: 'improve', round: 2, title: 'Say who works', why: 'w4', change: 'c4', status: 'waiting' },
      { id: 'p5', stage: 'improve', round: 2, why: 'has no title', change: 'c', status: 'waiting' },
      'not a proposal',
    ],
    asks: [
      { stage: 'direction', round: 0, at: '2026-12-30T09:51:00Z', outcome: 'found', agent: 'codex' },
      { stage: 'improve', round: 1, at: '2026-12-30T10:01:00Z', outcome: 'unavailable', reason: 'no answer', agent: 'gemini' },
      { stage: 'improve', round: 2, at: '2026-12-30T10:10:00Z', outcome: 'found', agent: 'codex' },
    ],
  },
};

const loopWith = (over: Record<string, unknown> = {}): MobileLoop => parseLoop({ ...RAW, ...over })!;

const textOf = (node: ReactTestInstance): string =>
  node.children.map((child) => (typeof child === 'string' ? child : textOf(child))).join('');

const buttons = (renderer: ReactTestRenderer, label: string) =>
  renderer.root.findAllByType(Button).filter((button) => button.props.label === t(label));

async function render(element: Parameters<typeof TestRenderer.create>[0]): Promise<ReactTestRenderer> {
  let renderer!: ReactTestRenderer;
  await act(async () => {
    renderer = TestRenderer.create(element);
  });
  mounted.push(renderer);
  return renderer;
}

const mounted: ReactTestRenderer[] = [];

beforeAll(() => resetLanguage('ko'));
afterAll(() => resetLanguage());

beforeEach(() => {
  mockParams = {};
  mockClient = undefined;
  mockCapabilities = ['loops', 'loopControl', 'loopProposals'];
  mockOpenURL.mockClear();
  jest.spyOn(require('react-native').Linking, 'openURL').mockImplementation(mockOpenURL as never);
  useLoopsStore.setState({ hosts: {} });
  useHostsStore.setState({
    hosts: [
      {
        id: 'h-p',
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
      'h-p': {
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
  jest.restoreAllMocks();
});

describe('a proposal as the phone reads it', () => {
  it('keeps what it knows, and only web addresses as links', () => {
    const { proposals } = loopWith();
    expect(proposals?.items.map((p) => p.id)).toEqual(['p1', 'p2', 'p3', 'p4']);
    expect(proposals?.items[2]).toMatchObject({
      stage: 'improve',
      round: 2,
      status: 'waiting',
      others: ['A filter: one more thing to set'],
      sources: [
        { name: 'Copilot Mobile', url: 'https://example.test/mobile', lesson: 'shows the step in hand' },
        { name: 'Odd one', lesson: 'its address is no web page' },
      ],
    });
    expect(proposals?.items[2]?.sources[1]).not.toHaveProperty('url');
    expect(proposals?.asks[1]).toMatchObject({ outcome: 'unavailable', reason: 'no answer', agent: 'gemini' });
    expect(loopWith({ proposals: undefined }).proposals).toBeUndefined();
  });

  it('waits only while the loop itself waits for the answer', () => {
    expect(waitingProposals(loopWith()).map((p) => p.id)).toEqual(['p3', 'p4']);
    expect(waitingProposals(loopWith({ state: 'running', pauseReason: null }))).toEqual([]);
    expect(waitingProposals(loopWith({ pauseReason: 'person' }))).toEqual([]);
    expect(waitingProposals(loopWith({ proposals: undefined }))).toEqual([]);
    expect(pauseReasonWords(loopWith(), t)).toBe(t('loop.ui.pause.proposal'));
    expect(pauseGuideKey(loopWith())).toBe('loop.ui.pause.guide.proposal');
  });

  it('names an improvement after the proposal it carries out, and tells two of one round apart', () => {
    const loop = loopWith();
    const [first, second, third] = loop.improvements ?? [];
    expect(improvementName(loop, first!, t)).toBe('One progress card');
    expect(improvementName(loop, second!, t)).toBe('Two lines of input');
    expect(improvementName(loop, third!, t)).toBe(t('loop.ui.lens.security'));
    expect(new Set((loop.improvements ?? []).map(improvementKey)).size).toBe(3);
  });

  it('says how each was answered and when it came up', () => {
    const [direction, auto, waiting] = loopWith().proposals!.items;
    expect(proposalChip(direction!, t).label).toBe(t('loop.ui.propose.chip.accepted'));
    expect(proposalChip(auto!, t).label).toBe(t('loop.ui.propose.chip.auto'));
    expect(proposalChip(waiting!, t)).toEqual({ label: t('loop.ui.propose.chip.waiting'), tone: 'wait' });
    expect(proposalChip({ status: 'declined' }, t).label).toBe(t('loop.ui.propose.chip.declined'));
    expect(proposalStageWords(direction!, t)).toBe(t('loop.ui.propose.stage.direction'));
    expect(proposalStageWords(waiting!, t)).toBe(t('loop.ui.propose.stage.improve', { n: 2 }));
  });
});

describe('the card that asks', () => {
  it('does or leaves one proposal, and lets the loop take the later ones by itself', async () => {
    const answer = jest.fn(async () => undefined);
    const renderer = await render(createElement(LoopProposalsCard, { loop: loopWith(), disabled: false, answer }));
    expect(renderer.root.findAllByProps({ testID: 'loop-proposal-waiting' }).length).toBeGreaterThan(0);
    const shown = textOf(renderer.root);
    expect(shown).toContain('Fold finished steps');
    expect(shown).toContain('The step in hand is what people look for');
    expect(shown).toContain(t('loop.ui.propose.by', { agent: 'Codex' }));
    expect(shown).toContain('no answer');

    await act(async () => buttons(renderer, 'loop.ui.propose.accept')[0]!.props.onPress());
    await act(async () => buttons(renderer, 'loop.ui.propose.decline')[1]!.props.onPress());
    await act(async () => buttons(renderer, 'loop.ui.propose.auto')[0]!.props.onPress());
    expect(answer.mock.calls).toEqual([
      [{ proposalId: 'p3', accept: true }],
      [{ proposalId: 'p4', accept: false }],
      [{ auto: true }],
    ]);
  });

  it('opens a source only at its web address', async () => {
    const renderer = await render(createElement(LoopProposalsCard, { loop: loopWith(), disabled: false, answer: null }));
    const links = renderer.root.findAllByType(Text).filter((node) => node.props.accessibilityRole === 'link');
    expect(links.map(textOf)).toEqual(['Copilot Mobile']);
    act(() => links[0]!.props.onPress());
    expect(mockOpenURL).toHaveBeenCalledWith('https://example.test/mobile');
  });

  it('takes no second press while the first is on its way, and says what went wrong', async () => {
    let fail!: (why: Error) => void;
    const answer = jest.fn(() => new Promise<void>((_, reject) => (fail = reject)));
    const renderer = await render(createElement(LoopProposalsCard, { loop: loopWith(), disabled: false, answer }));
    await act(async () => buttons(renderer, 'loop.ui.propose.accept')[0]!.props.onPress());
    expect(buttons(renderer, 'loop.ui.propose.decline').every((button) => button.props.disabled)).toBe(true);
    await act(async () => buttons(renderer, 'loop.ui.propose.accept')[1]!.props.onPress());
    expect(answer).toHaveBeenCalledTimes(1);
    await act(async () => fail(new Error('computer is away')));
    expect(textOf(renderer.root)).toContain('computer is away');
    expect(buttons(renderer, 'loop.ui.propose.accept')[0]!.props.disabled).toBe(false);
  });

  it('switches the automatic yes off again once nothing waits', async () => {
    const answer = jest.fn(async () => undefined);
    const running = loopWith({ state: 'running', pauseReason: null, proposals: { ...RAW.proposals, autoAccept: true } });
    const renderer = await render(createElement(LoopProposalsCard, { loop: running, disabled: false, answer }));
    expect(buttons(renderer, 'loop.ui.propose.accept')).toHaveLength(0);
    const toggle = renderer.root.findByType(Switch);
    expect(toggle.props.value).toBe(true);
    await act(async () => toggle.props.onValueChange(false));
    expect(answer).toHaveBeenCalledWith({ auto: false });
  });

  it('is not there for a loop that looks for none', async () => {
    const renderer = await render(
      createElement(LoopProposalsCard, { loop: loopWith({ proposals: undefined }), disabled: false, answer: null }),
    );
    expect(renderer.toJSON()).toBeNull();
  });
});

describe('answering and choosing from the phone', () => {
  const showLoop = async () => {
    const raw = loopWith();
    useLoopsStore.getState().apply('h-p', { protocol: 1, enabled: true, loops: [raw] }, 1);
    mockParams = { hostId: 'h-p', loopId: raw.id };
    return render(createElement(LoopDetailScreen));
  };

  it('posts the answer to the loop, and keeps the record that comes back', async () => {
    const calls: unknown[] = [];
    // The computer's loop: it works on once it is answered.
    let now: Record<string, unknown> = {};
    const channel: RelayChannel = {
      request: (method, path, body) => {
        calls.push([method, path, body]);
        now = { state: 'running', pauseReason: null };
        return Promise.resolve({ status: 200, body: { ...RAW, ...now } });
      },
      onNotify: () => () => undefined,
    };
    const loopProposal = createClient(channel).loopProposal;
    mockClient = {
      loops: jest.fn(async () => ({ protocol: 1, enabled: true, loops: [loopWith(now)] })),
      loopRounds: jest.fn(async () => ({ protocol: 1, rounds: {}, live: null })),
      loopProposal,
    };
    const renderer = await showLoop();
    await act(async () => buttons(renderer, 'loop.ui.propose.accept')[0]!.props.onPress());
    expect(calls).toEqual([['POST', '/m1/loops/loop-p/proposal', { proposalId: 'p3', accept: true }]]);
    expect(useLoopsStore.getState().hosts['h-p']?.data?.loops.find((l) => l.id === 'loop-p')?.state).toBe('running');
    expect(buttons(renderer, 'loop.ui.propose.accept')).toHaveLength(0);
  });

  it('shows the proposals of an older computer without buttons', async () => {
    mockCapabilities = ['loops', 'loopControl'];
    mockClient = {
      loops: jest.fn(async () => ({ protocol: 1, enabled: true, loops: [loopWith()] })),
      loopRounds: jest.fn(async () => ({ protocol: 1, rounds: {}, live: null })),
    };
    const renderer = await showLoop();
    expect(textOf(renderer.root)).toContain('Fold finished steps');
    expect(buttons(renderer, 'loop.ui.propose.accept')).toHaveLength(0);
    expect(buttons(renderer, 'loop.ui.propose.auto')).toHaveLength(0);
  });

  it('sends the choice only when there is one to send', () => {
    const added = addCustomCriterion(formFromDraft(undefined, 'Tidy it'), { description: 'Tests', command: 'npm test', folder: '' });
    if (!added.ok) throw new Error(added.errorKey);
    const { form } = added;
    const propose = (after: Parameters<typeof buildMobileLoopStartPayload>[2]) => {
      const built = buildMobileLoopStartPayload({ workspaceId: 'ws-1', agent: 'claude' }, form, after);
      if (!built.ok) throw new Error(built.errorKey);
      return built.payload;
    };
    expect(propose(DEFAULT_AFTER)).toMatchObject({ propose: 'ask', judge: 'auto' });
    expect(propose({ ...DEFAULT_AFTER, propose: 'auto', judge: 'codex' })).toMatchObject({ propose: 'auto', judge: 'codex' });
    expect(propose({ ...DEFAULT_AFTER, propose: 'off' })).not.toHaveProperty('propose');
  });

  it.each([
    [['loops', 'loopControl', 'loopProposals'], true],
    [['loops', 'loopControl'], false],
  ])('starts a loop with %j', async (capabilities, offered) => {
    mockCapabilities = capabilities;
    mockParams = { hostId: 'h-p' };
    const loopStart = jest.fn(async (_payload: unknown) => loopWith({ id: 'loop-new' }));
    mockClient = {
      loopDraft: jest.fn(async () => ({
        id: 'draft-1',
        workspaceId: 'ws-1',
        goal: '',
        criteria: [
          {
            id: 'c1',
            text: 'Tests pass',
            check: { kind: 'command', command: 'npm test', cwd: null },
            level: 'L2',
            status: 'pending' as const,
            evidence: null,
          },
        ],
        limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
      })),
      loopStart,
    } as never;
    const renderer = await render(createElement(LoopCreateScreen));
    const chip = (label: string) => renderer.root.findAll((node) => node.props.label === label && typeof node.props.onPress === 'function').at(-1);
    expect(Boolean(chip(t('loop.ui.create.proposeAuto')))).toBe(offered);
    expect(chip(t('loop.ui.create.judgeWorking', { agent: 'Claude' }))).toBeDefined();
    await act(async () => chip('Codex')!.props.onPress());
    if (offered) await act(async () => chip(t('loop.ui.create.proposeAuto'))!.props.onPress());
    await act(async () => renderer.root.findByProps({ testID: 'loop-create-goal' }).props.onChangeText('Tidy it'));
    await act(async () => buttons(renderer, 'loop.ui.create.start')[0]!.props.onPress());
    const sent = loopStart.mock.calls[0]?.[0] as Record<string, unknown>;
    expect(sent.judge).toBe('codex');
    expect(sent.propose).toBe(offered ? 'auto' : undefined);
  });
});

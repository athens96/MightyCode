import { createElement, type ReactNode } from 'react';
import { router } from 'expo-router';
import { StyleSheet, Text, View } from 'react-native';
import TestRenderer, { act, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { MobileClient } from '@/api/client';
import type { MobileSavedPrompt, MobileSessionDetail } from '@/api/types';
import { AssistantMarkdown } from '@/components/assistant-markdown';
import { resetLanguage, t } from '@/lib/i18n';

let mockParams: Record<string, string> = {};
let mockClient: Partial<MobileClient> | undefined;
let mockPanelExpanded = false;
let mockFileCapabilities: string[] = [];
let mockSetPanelExpanded: (next: boolean) => void = () => undefined;

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));

jest.mock('expo-router', () => {
  const React = require('react') as typeof import('react');
  return {
    Stack: Object.assign(() => null, { Screen: () => null }),
    router: { push: jest.fn(), back: jest.fn(), replace: jest.fn(), canGoBack: () => true },
    useLocalSearchParams: () => mockParams,
    useFocusEffect: (effect: () => void | (() => void)) => {
      React.useEffect(effect, [effect]);
    },
  };
});

jest.mock('expo-router/react-navigation', () => ({
  useHeaderHeight: () => 56,
}));

// MC-484: the pane's back-to-the-list hook reads the real stack, which these renders do not have.
jest.mock('@/hooks/use-pane-up-back', () => ({ usePaneUpBack: () => undefined }));

jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));

jest.mock('react-native-gesture-handler', () => {
  const chain = (): unknown =>
    new Proxy(
      {},
      {
        get: () => () => chain(),
      },
    );
  return {
    Gesture: { Pan: () => chain() },
    GestureDetector: ({ children }: { children: ReactNode }) => children,
  };
});

jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: () => [
    'mighty',
    ...mockFileCapabilities,
    'roles',
    'settings',
    'status',
    'style',
    'commands',
    'savedPrompts',
    'attachments',
    'submit-mode',
  ],
  useRunsAntigravity: () => true,
}));

jest.mock('@/hooks/use-long-poll', () => ({
  useLongPoll: () => ({ loading: false, error: undefined, needsRepair: false, refresh: jest.fn() }),
}));

jest.mock('@/hooks/use-now', () => ({
  useNow: () => Date.parse('2026-12-05T10:00:30Z'),
}));

jest.mock('@/hooks/use-panel-expanded', () => ({
  usePanelExpanded: () => {
    const React = require('react') as typeof import('react');
    const [expanded, setExpanded] = React.useState(mockPanelExpanded);
    mockSetPanelExpanded = setExpanded;
    return [expanded, setExpanded] as const;
  },
}));

jest.mock('@/lib/push/runtime', () => ({
  pushViewing: { enter: jest.fn(), leave: jest.fn() },
}));

jest.mock('@/components/icons', () => {
  const React = require('react') as typeof import('react');
  const RN = require('react-native') as typeof import('react-native');
  return {
    Icon: ({ name, size }: { name: string; size?: number }) =>
      React.createElement(RN.View, { testID: `icon-${name}`, accessibilityLabel: `size:${size ?? 24}` }),
  };
});

jest.mock('@/store/live', () => {
  const actual = jest.requireActual('@/store/live');
  return {
    ...actual,
    useHostClient: () => mockClient,
  };
});

import { useLiveStore } from '@/store/live';
import SessionScreen from '../../app/host/[hostId]/session/[sessionId]';

const HOST_ID = 'host-layout';
const SESSION_ID = 'sess-layout';

const SAVED_PROMPTS: MobileSavedPrompt[] = [
  { id: 'p-1', name: 'review', text: 'Review changes', scope: 'workspace' },
  { id: 'p-2', name: 'test', text: 'Run tests', scope: 'all' },
];

function makeDetail(): MobileSessionDetail {
  return {
    protocol: 1,
    revision: 7,
    session: {
      id: SESSION_ID,
      workspaceId: 'ws-1',
      title: '모바일 레이아웃 점검',
      kind: 'claude',
      provider: 'claude',
      model: 'claude-opus-4-6',
      status: 'running',
      revision: 7,
      terminal: false,
      pendingPermissions: 0,
      pendingQuestions: 0,
      queued: 0,
      updatedAt: '2026-12-05T10:00:00Z',
    },
    entries: [],
    hasOlder: false,
    permissions: [],
    queued: [],
    backgroundDone: 2,
    backgroundWork: [
      {
        id: 'bg-1',
        kind: 'run',
        title: 'npm test',
        status: 'running',
        startedAt: '2026-12-05T10:00:00Z',
        command: 'npm test',
        outputTail: ['running tests...'],
      },
    ],
    askTargets: [{ id: 'codex', label: 'Codex' }],
    settings: {
      editable: true,
      model: 'claude-opus-4-6',
      permissionMode: 'acceptEdits',
      effort: 'high',
      agentViewMode: 'mighty',
      mightyStyle: 'cli',
      styleId: 'cli',
      options: {
        models: [{ id: 'claude-opus-4-6', label: 'Opus 4.6' }],
        permissionModes: [{ id: 'acceptEdits', label: '파일 수정 허용' }],
        efforts: [{ id: 'high', label: '높음' }],
        mightyStyles: [],
        styles: [{ id: 'cli', label: '자유 요청', source: 'bundled' }],
      },
    },
    statusLine: {
      lines: [[{ text: 'main · 3 files changed', fg: '#4A5366' }]],
    },
    rateLimits: [
      { label: '5시간 한도', usedPercent: 42, resetsAt: '2026-12-05T15:00:00Z' },
      { label: '7일 한도', usedPercent: 18, resetsAt: '2026-12-10T00:00:00Z' },
    ],
    mighty: {
      style: 'cli',
      fanOut: true,
      log: {
        status: [
          { text: 'Opus 4.6 실행 중', ink: 'taskText' },
          { text: '하위 에이전트 2/2 실행 중', ink: 'agentText' },
        ],
        rows: [
          { id: 'log-1', at: Date.parse('2026-12-05T10:00:10Z'), who: 'Explore', ink: 'agentText', what: '시작' },
        ],
      },
      runs: [
        {
          id: 'r1',
          input: '모바일 에이전트 화면을 단순화해줘',
          status: 'running',
          progress: {
            title: '진행 상황',
            heading: '요청 1',
            request: '모바일 에이전트 화면을 단순화해줘',
            stateWord: '실행 중',
            status: 'running',
            count: '1/2',
            hidden: 0,
            running: true,
            rows: [
              { index: 0, text: '1. 구조 파악', state: 'done', startedAt: Date.parse('2026-12-05T10:00:00Z'), endedAt: Date.parse('2026-12-05T10:00:10Z') },
              { index: 1, text: '2. 화면 정리', state: 'current', startedAt: Date.parse('2026-12-05T10:00:10Z') },
            ],
          },
          blocks: [
            {
              id: 'r1:main',
              kind: 'main',
              title: '요청 1',
              status: 'running',
              activity: ['세션 화면 컴포넌트 편집 중'],
            },
          ],
        },
      ],
    },
  };
}

function allTexts(renderer: ReactTestRenderer): string[] {
  return renderer.root.findAllByType(Text).map((node: ReactTestInstance) =>
    [node.props.children].flat(3).filter((part) => typeof part === 'string' || typeof part === 'number').join(''),
  );
}

function byTestID(renderer: ReactTestRenderer, id: string): ReactTestInstance {
  const found = renderer.root.findAll((node) => node.props.testID === id && typeof node.type !== 'string');
  if (found.length === 0) throw new Error(`no node with testID=${id}`);
  return found[0]!;
}

function findAllByTestID(renderer: ReactTestRenderer, id: string): ReactTestInstance[] {
  return renderer.root.findAll((node) => node.props.testID === id && typeof node.type !== 'string');
}

describe('mobile agent session screen layout and tight composer', () => {
  let renderer: ReactTestRenderer | undefined;

  beforeAll(() => resetLanguage('ko'));
  afterAll(() => resetLanguage());

  beforeEach(() => {
    mockParams = { hostId: HOST_ID, sessionId: SESSION_ID };
    mockPanelExpanded = false;
    mockFileCapabilities = [];
    jest.mocked(router.push).mockClear();
    mockClient = {
      commands: jest.fn(async () => ({ protocol: 1 as const, commands: [] })),
      savedPrompts: jest.fn(async () => SAVED_PROMPTS),
      onNotify: jest.fn(() => () => undefined),
      onStateChange: jest.fn(() => () => undefined),
    };
    useLiveStore.setState({ states: {}, details: {}, commands: {} });
    useLiveStore.getState().applyDetail(HOST_ID, SESSION_ID, makeDetail(), true);
  });

  afterEach(() => {
    act(() => renderer?.unmount());
    renderer = undefined;
  });

  async function mountScreen(initiallyExpanded = false): Promise<ReactTestRenderer> {
    mockPanelExpanded = initiallyExpanded;
    await act(async () => {
      renderer = TestRenderer.create(createElement(SessionScreen));
      await Promise.resolve();
      await Promise.resolve();
    });
    return renderer!;
  }

  it('opens each final answer in its own workspace and run in both the blocks and log views', async () => {
    mockFileCapabilities = ['files'];
    const detail = makeDetail();
    const text = '[시안](/project/out/화면%20A.html)';
    const path = 'out/화면 A.html';
    const ids = ['previous', 'latest'];
    detail.session.status = 'completed';
    detail.entries = ['unrelated', ...ids].map((id) => ({
      id: `answer-${id}`, kind: 'assistant', text, timestamp: detail.session.updatedAt, provider: 'codex',
    }));
    detail.mighty!.runs = ids.map((id) => ({
      id, status: 'completed', input: id,
      blocks: [{ id: `${id}:main`, kind: 'main', title: id, status: 'completed', output: text }],
      result: id === 'latest' ? text : undefined,
      resultEntryId: `answer-${id}`,
      resultFiles: [{ path }],
    }));
    useLiveStore.getState().applyState(HOST_ID, {
      protocol: 1, revision: 7, hostName: 'Mac', sessions: [detail.session],
      workspaces: [{ id: 'another', name: 'Other', path: '/other' }, { id: 'ws-1', name: 'Project', path: '/project' }],
    }, true);
    useLiveStore.getState().applyDetail(HOST_ID, SESSION_ID, detail, true);
    const view = await mountScreen();
    const links = () => view.root.findAllByType(AssistantMarkdown).flatMap((body) =>
      body.findAllByType(Text).filter((node) => node.props.accessibilityRole === 'link' && node.props.onPress),
    );
    function verifyDestinations() {
      const buttons = links();
      expect(buttons).toHaveLength(2);
      jest.mocked(router.push).mockClear();
      for (const button of buttons) act(() => button.props.onPress());
      expect(jest.mocked(router.push).mock.calls).toEqual(ids.map((run) => [{
        pathname: '/host/[hostId]/workspace/[workspaceId]/file',
        params: { hostId: HOST_ID, workspaceId: 'ws-1', session: SESSION_ID, run, path },
      }]));
    }
    verifyDestinations();
    const log = view.root.find((node) => node.props.accessibilityLabel === t('phone.session.view.log') && node.props.onPress);
    act(() => log.props.onPress());
    expect(view.root.findAllByType(AssistantMarkdown)).toHaveLength(3);
    verifyDestinations();

    // The same transcript can outlive a host's verification of its files.
    act(() => useLiveStore.getState().applyDetail(HOST_ID, SESSION_ID, {
      ...detail, revision: 8, mighty: { ...detail.mighty!, runs: [] },
    }, true));
    expect(links()).toHaveLength(0);
    expect(allTexts(view).join(' ')).toContain('시안');
  });

  it('never uses the parent folder to guess an absolute link in a child checkout', async () => {
    mockFileCapabilities = ['files'];
    const detail = makeDetail();
    detail.session.parentSessionId = 'parent';
    const result = '[원본](/project/out/view.html) [작업본](out/view.html)';
    detail.mighty!.runs = [{
      id: 'child-run', input: '시안', status: 'completed', result,
      blocks: [{ id: 'main', kind: 'main', title: '시안', status: 'completed' }],
      resultFiles: [{ path: 'out/view.html' }], resultFolder: '0123456789abcdef',
    }];
    useLiveStore.getState().applyState(HOST_ID, {
      protocol: 1, revision: 1, hostName: 'Mac', sessions: [detail.session],
      workspaces: [{ id: 'ws-1', name: 'Project', path: '/project' }],
    }, true);
    useLiveStore.getState().applyDetail(HOST_ID, SESSION_ID, detail, true);
    const view = await mountScreen();
    const links = () => view.root.findAllByType(Text).filter((node) => node.props.accessibilityRole === 'link' && node.props.onPress);
    expect(links()).toHaveLength(0);
    expect(allTexts(view)).toContain('view.html');
    mockFileCapabilities = ['files', 'fileChanges'];
    act(() => useLiveStore.getState().applyDetail(HOST_ID, SESSION_ID, { ...detail, revision: 8 }));
    expect(links()).toHaveLength(1);
    expect(links()[0]!.props.children).toContain('작업본');
    act(() => links()[0]!.props.onPress());
    expect(router.push).toHaveBeenCalledWith(expect.objectContaining({
      params: { hostId: HOST_ID, workspaceId: 'ws-1', session: SESSION_ID, run: 'child-run', path: 'out/view.html', folder: '0123456789abcdef' },
    }));
  });

  it('never cuts a workspace link down to a pane that runs in its own folder without a worktree bar', async () => {
    // MC-428: a usage-limit continuation in the original worktree, or an independent bot in its own folder.
    mockFileCapabilities = ['files', 'fileChanges'];
    const detail = makeDetail();
    detail.session.ownFolder = true;
    const result = '[원본](/project/out/view.html) [작업본](out/view.html)';
    detail.mighty!.runs = [{
      id: 'run-1', input: '시안', status: 'completed', result,
      blocks: [{ id: 'main', kind: 'main', title: '시안', status: 'completed' }],
      resultFiles: [{ path: 'out/view.html' }],
    }];
    useLiveStore.getState().applyState(HOST_ID, {
      protocol: 1, revision: 1, hostName: 'Mac', sessions: [detail.session],
      workspaces: [{ id: 'ws-1', name: 'Project', path: '/project' }],
    }, true);
    useLiveStore.getState().applyDetail(HOST_ID, SESSION_ID, detail, true);
    const view = await mountScreen();
    const links = () => view.root.findAllByType(Text).filter((node) => node.props.accessibilityRole === 'link' && node.props.onPress);
    expect(links()).toHaveLength(1);
    expect(links()[0]!.props.children).toContain('작업본');
  });

  it('hides the top background work and session log strips, keeping progress, workflow, and input only', async () => {
    const view = await mountScreen(false);
    const texts = allTexts(view);

    // The two cluttered top strips are gone from the agent screen.
    expect(texts).not.toContain(t('plan.background.title'));
    expect(texts.some((line) => line.includes('끝남 2개'))).toBe(false);
    expect(findAllByTestID(view, 'mighty-log')).toHaveLength(0);
    expect(findAllByTestID(view, 'mighty-log-status')).toHaveLength(0);
    expect(texts.some((line) => line.includes('하위 에이전트 2/2 실행 중'))).toBe(false);

    // The three essential areas remain visible: progress, workflow, and input.
    expect(findAllByTestID(view, 'mighty-progress')).toHaveLength(1);
    expect(texts).toContain('진행 상황');
    expect(findAllByTestID(view, 'mighty-block-r1:main')).toHaveLength(1);
    expect(findAllByTestID(view, 'session-panel')).toHaveLength(1);
    expect(findAllByTestID(view, 'composer-bar')).toHaveLength(1);
  });

  it('keeps the collapsed input dock vertically tight across panel row, view switch, prompt/ask strips, and composer field', async () => {
    const view = await mountScreen(false);

    // Panel starts collapsed: body is hidden and toggle row is compact.
    expect(findAllByTestID(view, 'session-panel-body')).toHaveLength(0);
    const toggle = byTestID(view, 'session-panel-toggle');
    const toggleStyle = StyleSheet.flatten(toggle.props.style({ pressed: false }));
    expect(toggleStyle.minHeight).toBeLessThanOrEqual(30);

    // SegmentedControl view switch uses compact icon tabs (not the old 44pt height / 24pt icons).
    const tabs = view.root.findAll(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityRole === 'tab',
    );
    expect(tabs).toHaveLength(2);
    for (const tab of tabs) {
      const style = StyleSheet.flatten(tab.props.style);
      expect(style.minHeight).toBeLessThanOrEqual(28);
      expect(style.minWidth).toBeLessThanOrEqual(34);
    }
    const flowIcon = byTestID(view, 'icon-flow');
    expect(flowIcon.props.accessibilityLabel).toBe('size:16');

    const stopBtn = view.root.find(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel === t('phone.composer.stop'),
    );
    const stopStyle = StyleSheet.flatten(stopBtn.props.style({ pressed: false }));
    expect(stopStyle.height).toBeLessThanOrEqual(30);

    // Composer bar, field, input, attach button, voice mic, and auxiliary strips are tightly spaced vertically.
    const composerBarStyle = StyleSheet.flatten(byTestID(view, 'composer-bar').props.style);
    expect(composerBarStyle.paddingTop).toBeLessThanOrEqual(2);

    const fieldStyle = StyleSheet.flatten(byTestID(view, 'composer-field').props.style);
    expect(fieldStyle.minHeight).toBeLessThanOrEqual(38);

    const inputStyle = StyleSheet.flatten(byTestID(view, 'composer-input').props.style);
    expect(inputStyle.minHeight).toBeLessThanOrEqual(30);
    expect(inputStyle.paddingTop).toBeLessThanOrEqual(4);
    expect(inputStyle.paddingBottom).toBeLessThanOrEqual(4);

    const attachBtn = view.root.find(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel === t('phone.composer.attach'),
    );
    const attachStyle = StyleSheet.flatten(attachBtn.props.style({ pressed: false }));
    expect(attachStyle.height).toBeLessThanOrEqual(38);

    const micBtn = view.root.find(
      (node) => node.props.testID === 'composer-voice-mic' && typeof node.props.style === 'function',
    );
    const micStyle = StyleSheet.flatten(micBtn.props.style({ pressed: false }));
    expect(micStyle.height).toBeLessThanOrEqual(30);

    const askPill = view.root.find(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel === t('composer.ask.menuLabel'),
    );
    const askStyle = StyleSheet.flatten(askPill.props.style({ pressed: false }));
    expect(askStyle.paddingVertical).toBeLessThanOrEqual(2);

    const promptChip = view.root.find(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel === '/prompt:review',
    );
    const promptChipStyle = StyleSheet.flatten(promptChip.props.style({ pressed: false }));
    expect(promptChipStyle.paddingVertical).toBeLessThanOrEqual(2);
  });

  it('keeps the expanded input panel vertically tight across settings chips and status line, and collapses cleanly', async () => {
    const view = await mountScreen(false);
    const toggle = byTestID(view, 'session-panel-toggle');

    // Expand the session settings/status panel.
    act(() => toggle.props.onPress());

    const body = byTestID(view, 'session-panel-body');
    const bodyContainerStyle = StyleSheet.flatten(body.props.contentContainerStyle);
    expect(bodyContainerStyle.paddingTop).toBeLessThanOrEqual(2);
    expect(bodyContainerStyle.gap).toBeLessThanOrEqual(2);
    const bodyScrollStyle = StyleSheet.flatten(body.props.style);
    // Max height stays compact (<= 28% of default 1334 test window height).
    expect(bodyScrollStyle.maxHeight).toBeLessThanOrEqual(Math.round(1334 * 0.28));

    // Setting chips render in compact form inside the expanded panel.
    const modelChipText = view.root.find(
      (node) => node.type === Text && [node.props.children].flat(3).join('') === '모델: Opus 4.6',
    );
    const modelChipTextStyle = StyleSheet.flatten(modelChipText.props.style);
    expect(modelChipTextStyle.fontSize).toBeLessThanOrEqual(11.5);
    const modelChipWrapStyle = StyleSheet.flatten(modelChipText.parent!.props.style);
    expect(modelChipWrapStyle.paddingVertical).toBeLessThanOrEqual(2);

    // StatusLineView drops redundant top margin and uses tight vertical padding & line height.
    const statusView = byTestID(view, 'status-line-view');
    const statusWrapStyle = StyleSheet.flatten(statusView.props.style);
    expect(statusWrapStyle.marginTop ?? 0).toBe(0);
    expect(statusWrapStyle.paddingVertical).toBeLessThanOrEqual(4);

    const statusLineText = statusView.findAllByType(Text).find((node) =>
      [node.props.children].flat(3).join('').includes('main · 3 files changed'),
    );
    expect(statusLineText).toBeDefined();
    const statusParentStyle = StyleSheet.flatten(statusLineText!.parent!.props.style);
    expect(statusParentStyle.lineHeight).toBeLessThanOrEqual(16);

    // Collapsing again hides the body cleanly.
    act(() => byTestID(view, 'session-panel-toggle').props.onPress());
    expect(findAllByTestID(view, 'session-panel-body')).toHaveLength(0);
    expect(typeof mockSetPanelExpanded).toBe('function');
  });

  it('keeps idle send button compact and never re-introduces background or log strips across view switches', async () => {
    const idleDetail = makeDetail();
    idleDetail.revision = 8;
    idleDetail.session.status = 'idle';
    useLiveStore.getState().applyDetail(HOST_ID, SESSION_ID, idleDetail, true);

    const view = await mountScreen(false);
    const sendBtn = view.root.find(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel === t('phone.composer.send'),
    );
    const sendStyle = StyleSheet.flatten(sendBtn.props.style({ pressed: false }));
    expect(sendStyle.height).toBeLessThanOrEqual(30);

    // Switch to log view and back to flow view: neither removed strip ever appears.
    const logTab = view.root.find(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel === t('phone.session.view.log'),
    );
    const flowTab = view.root.find(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel === t('phone.session.view.blocks'),
    );

    act(() => logTab.props.onPress());
    expect(findAllByTestID(view, 'mighty-log')).toHaveLength(0);
    expect(allTexts(view)).not.toContain(t('plan.background.title'));

    act(() => flowTab.props.onPress());
    expect(findAllByTestID(view, 'mighty-log')).toHaveLength(0);
    expect(allTexts(view)).not.toContain(t('plan.background.title'));
    expect(findAllByTestID(view, 'mighty-progress')).toHaveLength(1);
  });
});

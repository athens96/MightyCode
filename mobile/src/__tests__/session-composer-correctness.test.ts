import { createElement, type ReactNode } from 'react';
import { ScrollView, StyleSheet, Text } from 'react-native';
import TestRenderer, { act, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { MobileClient } from '@/api/client';
import type { MobilePermission, MobileSessionDetail, MobileSettings } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';

let mockParams: Record<string, string> = {};
let mockClient: Partial<MobileClient> | undefined;
let mockPanelExpanded = true;
const mockPanelWrites: boolean[] = [];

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
  useCapabilities: () => ['mighty', 'roles', 'settings', 'status', 'style', 'submit-mode'],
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
    const update = (next: boolean) => {
      mockPanelWrites.push(next);
      setExpanded(next);
    };
    return [expanded, update] as const;
  },
}));

jest.mock('@/lib/push/runtime', () => ({
  pushViewing: { enter: jest.fn(), leave: jest.fn() },
}));

jest.mock('@/components/icons', () => {
  const React = require('react') as typeof import('react');
  const RN = require('react-native') as typeof import('react-native');
  return {
    Icon: ({ name }: { name: string }) => React.createElement(RN.View, { testID: `icon-${name}` }),
  };
});

jest.mock('@/store/live', () => {
  const actual = jest.requireActual('@/store/live');
  return {
    ...actual,
    useHostClient: () => mockClient,
  };
});

import { Composer } from '@/components/composer';
import { SessionHeader } from '@/components/session-header';
import { SessionPanel } from '@/components/session-panel';
import { useLiveStore } from '@/store/live';
import SessionScreen from '../../app/host/[hostId]/session/[sessionId]';

const HOST_ID = 'host-correctness';
const SESSION_ID = 'sess-correctness';

const LONG_SETTINGS: MobileSettings = {
  editable: true,
  model: 'anthropic/claude-opus-4-6-very-long-custom-model-identifier-20260514',
  permissionMode: 'acceptEdits',
  effort: 'high',
  agentViewMode: 'mighty',
  mightyStyle: 'cli',
  styleId: 'third-party-style',
  options: {
    models: [
      {
        id: 'anthropic/claude-opus-4-6-very-long-custom-model-identifier-20260514',
        label: 'anthropic/claude-opus-4-6-very-long-custom-model-identifier-20260514',
      },
    ],
    permissionModes: [{ id: 'acceptEdits', label: '파일 수정 허용' }],
    efforts: [{ id: 'high', label: '높음' }],
    mightyStyles: [],
    styles: [
      {
        id: 'third-party-style',
        label: 'super-long-repository-workflow-style',
        source: 'repository',
      },
    ],
  },
};

function makePlanPermission(id: string): MobilePermission {
  return {
    id,
    runId: 'run-1',
    toolName: 'ExitPlanMode',
    title: '계획 승인',
    fields: [],
    summary: '변경 계획 검토',
    canAllow: true,
    plan: '# 계획\n1. 인풋창 수정\n2. 테스트 추가',
    receivedAt: '2026-12-05T10:00:00Z',
  };
}

function makeDetail(revision: number, permissions: MobilePermission[] = []): MobileSessionDetail {
  return {
    protocol: 1,
    revision,
    session: {
      id: SESSION_ID,
      workspaceId: 'ws-1',
      title: '정확성 점검',
      kind: 'claude',
      provider: 'claude',
      model: LONG_SETTINGS.model,
      status: permissions.length > 0 ? 'running' : 'idle',
      revision,
      terminal: false,
      pendingPermissions: permissions.length,
      pendingQuestions: 0,
      queued: 0,
      updatedAt: '2026-12-05T10:00:00Z',
    },
    entries: [],
    hasOlder: false,
    permissions,
    queued: [],
    settings: LONG_SETTINGS,
    mighty: {
      style: 'cli',
      runs: [
        {
          id: 'run-1',
          input: '계획 세워줘',
          status: 'running',
          blocks: [{ id: 'run-1:main', kind: 'main', title: '요청 1', status: 'running' }],
        },
      ],
    },
  };
}

function findAllByTestID(view: ReactTestRenderer, id: string): ReactTestInstance[] {
  return view.root.findAll((node) => node.props.testID === id && typeof node.type !== 'string');
}

describe('mobile session dock correctness edge cases', () => {
  let renderer: ReactTestRenderer | undefined;

  beforeAll(() => resetLanguage('ko'));
  afterAll(() => resetLanguage());

  beforeEach(() => {
    mockParams = { hostId: HOST_ID, sessionId: SESSION_ID };
    mockPanelExpanded = true;
    mockPanelWrites.length = 0;
    mockClient = {
      onNotify: jest.fn(() => () => undefined),
      onStateChange: jest.fn(() => () => undefined),
    };
    useLiveStore.setState({ states: {}, details: {}, commands: {} });
  });

  afterEach(() => {
    act(() => renderer?.unmount());
    renderer = undefined;
  });

  it('auto-collapses an expanded SessionPanel while a PlanCard is docked, allows peeking without clobbering preference, and restores afterwards', async () => {
    useLiveStore.getState().applyDetail(HOST_ID, SESSION_ID, makeDetail(1, [makePlanPermission('plan-1')]), true);

    await act(async () => {
      renderer = TestRenderer.create(createElement(SessionScreen));
      await Promise.resolve();
    });

    // Remembered choice is expanded=true, but PlanCard is docked so panel stays collapsed to avoid crushing the viewport.
    expect(renderer!.root.findAll((node) => node.type === ScrollView && node.props.testID === 'session-panel-body')).toHaveLength(0);

    // Tapping the toggle peeks at the panel for this plan without rewriting the persisted expanded preference.
    const toggle = findAllByTestID(renderer!, 'session-panel-toggle')[0]!;
    act(() => toggle.props.onPress());
    expect(renderer!.root.findAll((node) => node.type === ScrollView && node.props.testID === 'session-panel-body')).toHaveLength(1);
    expect(mockPanelWrites).toEqual([]);

    // Once the plan card is cleared, the remembered expanded preference resumes cleanly.
    act(() => {
      useLiveStore.getState().applyDetail(HOST_ID, SESSION_ID, makeDetail(2, []), true);
    });
    expect(renderer!.root.findAll((node) => node.type === ScrollView && node.props.testID === 'session-panel-body')).toHaveLength(1);
  });

  it('does not collapse SessionPanel ScrollView to 0px when maxHeight is 0 or non-finite', () => {
    for (const invalidHeight of [0, -10, Number.NaN, Number.POSITIVE_INFINITY]) {
      act(() => {
        renderer = TestRenderer.create(
          createElement(
            SessionPanel,
            {
              summary: 'Opus 4.6',
              expanded: true,
              maxHeight: invalidHeight,
              onToggle: () => undefined,
            },
            createElement(Text, null, '설정 내용'),
          ),
        );
      });
      const body = renderer!.root.find((node) => node.type === ScrollView && node.props.testID === 'session-panel-body');
      expect(body.props.style).toBeUndefined();
      act(() => renderer!.unmount());
      renderer = undefined;
    }
  });

  it('constrains compact SessionHeader setting chips to single-line truncation within container width', () => {
    act(() => {
      renderer = TestRenderer.create(
        createElement(SessionHeader, {
          detail: makeDetail(1),
          settings: LONG_SETTINGS,
          showStatus: false,
          styleAware: true,
          onEditSetting: () => undefined,
        }),
      );
    });

    const modelText = renderer!.root.find(
      (node) => node.type === Text && [node.props.children].flat(3).join('').includes('very-long-custom-model'),
    );
    expect(modelText.props.numberOfLines).toBe(1);
    expect(StyleSheet.flatten(modelText.props.style).flexShrink).toBe(1);
    expect(StyleSheet.flatten(modelText.parent!.props.style).maxWidth).toBe('100%');
    expect(StyleSheet.flatten(modelText.parent!.parent!.props.style).maxWidth).toBe('100%');
  });

  it('disables Android font padding on the tightened Composer input and guards submit when disabled or sending', () => {
    const sent: string[] = [];
    const mountComposer = (overrides: Partial<Parameters<typeof Composer>[0]> = {}) => {
      act(() => {
        renderer = TestRenderer.create(
          createElement(Composer, {
            text: '한글 입력 테스트',
            onChangeText: () => undefined,
            disabled: false,
            terminal: false,
            running: false,
            sending: false,
            submitModes: true,
            commands: [],
            onSend: (value) => sent.push(value),
            onStop: () => undefined,
            onCommand: () => undefined,
            ...overrides,
          }),
        );
      });
      return renderer!;
    };

    const view = mountComposer();
    const input = findAllByTestID(view, 'composer-input')[0]!;
    const inputStyle = StyleSheet.flatten(input.props.style);
    expect(inputStyle.includeFontPadding).toBe(false);
    expect(inputStyle.textAlignVertical).toBe('center');
    act(() => view.unmount());

    // Even if onPress fires programmatically while disabled or sending, submit refuses to double-send.
    const disabledView = mountComposer({ disabled: true });
    const disabledSend = disabledView.root.find(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel === t('phone.composer.send'),
    );
    act(() => disabledSend.props.onPress());
    expect(sent).toEqual([]);
    act(() => disabledView.unmount());

    const sendingView = mountComposer({ sending: true });
    const sendingSend = sendingView.root.find(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel === t('phone.composer.send'),
    );
    act(() => sendingSend.props.onPress());
    expect(sent).toEqual([]);
    act(() => sendingView.unmount());
    renderer = undefined;
  });
});

import { createElement } from 'react';
import { StyleSheet, Text, View } from 'react-native';
import TestRenderer, { act, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { MobileSavedPrompt, MobileSessionDetail, MobileSettings } from '@/api/types';

jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));

import { Composer } from '@/components/composer';
import { SessionHeader } from '@/components/session-header';
import { resetLanguage, t } from '@/lib/i18n';

function verticalHitSlop(raw: unknown): number {
  if (typeof raw === 'number') return raw * 2;
  if (raw && typeof raw === 'object') {
    const slop = raw as { top?: number; bottom?: number };
    return (slop.top ?? 0) + (slop.bottom ?? 0);
  }
  return 0;
}

const PROMPTS: MobileSavedPrompt[] = [
  { id: 'p-1', name: 'review', text: 'Review changes', scope: 'workspace' },
];

const SETTINGS: MobileSettings = {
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
};

const DETAIL: MobileSessionDetail = {
  protocol: 1,
  revision: 1,
  session: {
    id: 'sess-ux',
    workspaceId: 'ws-1',
    title: 'UX 테스트',
    kind: 'claude',
    provider: 'claude',
    model: 'claude-opus-4-6',
    status: 'idle',
    revision: 1,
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
};

describe('tightened mobile input dock UX touch targets', () => {
  let renderer: ReactTestRenderer | undefined;

  beforeAll(() => resetLanguage('ko'));
  afterAll(() => resetLanguage());

  afterEach(() => {
    act(() => renderer?.unmount());
    renderer = undefined;
  });

  function findPressable(view: ReactTestRenderer, label: string): ReactTestInstance {
    return view.root.find(
      (node) => typeof node.props.style === 'function' && node.props.accessibilityLabel === label,
    );
  }

  it('keeps ask pill and saved prompt chips comfortably tappable (>= 26pt effective height) while staying vertically compact', () => {
    act(() => {
      renderer = TestRenderer.create(
        createElement(Composer, {
          text: '',
          onChangeText: () => undefined,
          disabled: false,
          terminal: false,
          running: false,
          sending: false,
          submitModes: true,
          commands: [],
          savedPrompts: PROMPTS,
          ask: { busy: false, onOpen: () => undefined },
          onSend: () => undefined,
          onSendSavedPrompt: () => undefined,
          onInsertSavedPrompt: () => undefined,
          onStop: () => undefined,
          onCommand: () => undefined,
        }),
      );
    });

    const askPill = findPressable(renderer!, t('composer.ask.menuLabel'));
    const askStyle = StyleSheet.flatten(askPill.props.style({ pressed: false }));
    expect(askStyle.minHeight).toBeGreaterThanOrEqual(24);
    expect(askStyle.minHeight).toBeLessThanOrEqual(28);
    expect(askStyle.justifyContent).toBe('center');
    expect((askStyle.minHeight as number) + verticalHitSlop(askPill.props.hitSlop)).toBeGreaterThanOrEqual(26);

    const promptChip = findPressable(renderer!, '/prompt:review');
    const promptStyle = StyleSheet.flatten(promptChip.props.style({ pressed: false }));
    expect(promptStyle.minHeight).toBeGreaterThanOrEqual(24);
    expect(promptStyle.minHeight).toBeLessThanOrEqual(28);
    expect((promptStyle.minHeight as number) + verticalHitSlop(promptChip.props.hitSlop)).toBeGreaterThanOrEqual(26);
  });

  it('keeps compact SessionHeader setting chips comfortably tappable (>= 28pt effective height) while staying compact', () => {
    act(() => {
      renderer = TestRenderer.create(
        createElement(
          View,
          null,
          createElement(SessionHeader, {
            detail: DETAIL,
            settings: SETTINGS,
            showStatus: false,
            styleAware: true,
            onEditSetting: () => undefined,
          }),
        ),
      );
    });

    const modelLabel = renderer!.root.find(
      (node) => node.type === Text && [node.props.children].flat(3).join('') === '모델: Opus 4.6',
    );
    const chipViewStyle = StyleSheet.flatten(modelLabel.parent!.props.style);
    const chipPressable = renderer!.root.find(
      (node) =>
        typeof node.props.onPress === 'function' &&
        node.props.accessibilityRole === 'button' &&
        node.findAllByType(Text).some((text) => [text.props.children].flat(3).join('') === '모델: Opus 4.6'),
    );
    expect(chipViewStyle.minHeight).toBeGreaterThanOrEqual(26);
    expect(chipViewStyle.minHeight).toBeLessThanOrEqual(30);
    expect((chipViewStyle.minHeight as number) + verticalHitSlop(chipPressable.props.hitSlop)).toBeGreaterThanOrEqual(28);
  });
});

import { createElement } from 'react';
import { StyleSheet, View } from 'react-native';
import TestRenderer, { act, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { MobileSavedPrompt, MobileSessionDetail, MobileSettings } from '@/api/types';

jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));

import { Composer } from '@/components/composer';
import { SessionHeader } from '@/components/session-header';
import { SessionPanel } from '@/components/session-panel';
import { SegmentedControl } from '@/components/ui';
import { resetLanguage, t } from '@/lib/i18n';

type Slop = { top: number; bottom: number; left: number; right: number };

function normalizeHitSlop(raw: unknown): Slop {
  if (typeof raw === 'number') return { top: raw, bottom: raw, left: raw, right: raw };
  if (raw && typeof raw === 'object') {
    const slop = raw as Partial<Slop>;
    return {
      top: slop.top ?? 0,
      bottom: slop.bottom ?? 0,
      left: slop.left ?? 0,
      right: slop.right ?? 0,
    };
  }
  return { top: 0, bottom: 0, left: 0, right: 0 };
}

function numeric(value: unknown): number {
  return typeof value === 'number' ? value : 0;
}

const PROMPTS: MobileSavedPrompt[] = [
  { id: 'p-1', name: 'deploy', text: 'Deploy to staging', scope: 'workspace' },
  { id: 'p-2', name: 'reset', text: 'Reset workspace', scope: 'all' },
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
    id: 'sess-1',
    workspaceId: 'ws-1',
    title: '테스트',
    kind: 'claude',
    provider: 'claude',
    model: 'claude-opus-4-6',
    status: 'running',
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

describe('tightened mobile input dock hit-target isolation', () => {
  let renderer: ReactTestRenderer | undefined;

  beforeAll(() => resetLanguage('ko'));
  afterAll(() => resetLanguage());

  afterEach(() => {
    act(() => renderer?.unmount());
    renderer = undefined;
  });

  function mountDock(expanded: boolean): ReactTestRenderer {
    act(() => {
      renderer = TestRenderer.create(
        createElement(
          View,
          null,
          createElement(
            SessionPanel,
            {
              summary: 'Opus 4.6 · 높음 · 파일 수정 허용',
              expanded,
              maxHeight: 240,
              onToggle: () => undefined,
              accessory: createElement(SegmentedControl, {
                compact: true,
                options: [
                  { id: 'log', label: t('phone.session.view.log'), icon: 'log' },
                  { id: 'blocks', label: t('phone.session.view.blocks'), icon: 'flow' },
                ],
                value: 'blocks',
                onChange: () => undefined,
              }),
            },
            createElement(SessionHeader, {
              detail: DETAIL,
              settings: SETTINGS,
              showStatus: false,
              styleAware: true,
              onEditSetting: () => undefined,
            }),
          ),
          createElement(Composer, {
            text: '다음 작업',
            onChangeText: () => undefined,
            disabled: false,
            terminal: false,
            running: true,
            sending: false,
            submitModes: true,
            commands: [],
            savedPrompts: PROMPTS,
            attachments: {
              files: [],
              progress: {},
              uploading: false,
              pickImages: async () => undefined,
              pickDocuments: async () => undefined,
              remove: () => undefined,
              cancel: () => undefined,
            },
            ask: { busy: false, onOpen: () => undefined },
            onSend: () => undefined,
            onSendSavedPrompt: () => undefined,
            onInsertSavedPrompt: () => undefined,
            onStop: () => undefined,
            onCommand: () => undefined,
          }),
        ),
      );
    });
    return renderer!;
  }

  function findPressable(view: ReactTestRenderer, predicate: (node: ReactTestInstance) => boolean): ReactTestInstance {
    return view.root.find((node) => typeof node.props.style === 'function' && predicate(node));
  }

  it('prevents hitSlop from overlapping across gaps around one-tap saved prompts, ask pill, panel row, and field controls', () => {
    const view = mountDock(false);

    const bar = view.root.find((node) => node.props.testID === 'composer-bar' && typeof node.type !== 'string');
    const barStyle = StyleSheet.flatten(bar.props.style);
    const barPaddingTop = numeric(barStyle.paddingTop);
    const barGap = numeric(barStyle.gap);

    const field = view.root.find((node) => node.props.testID === 'composer-field' && typeof node.type !== 'string');
    const fieldStyle = StyleSheet.flatten(field.props.style);
    const fieldGap = numeric(fieldStyle.gap);
    const fieldPaddingTop = numeric(fieldStyle.paddingTop);

    const promptsRow = view.root.find(
      (node) => node.props.contentContainerStyle && StyleSheet.flatten(node.props.contentContainerStyle)?.flexDirection === 'row',
    );
    const promptsGap = numeric(StyleSheet.flatten(promptsRow.props.contentContainerStyle).gap);

    const panelToggle = findPressable(view, (node) => node.props.testID === 'session-panel-toggle');
    const tabs = view.root.findAll((node) => typeof node.props.onPress === 'function' && node.props.accessibilityRole === 'tab');
    expect(tabs).toHaveLength(2);
    const askPill = findPressable(view, (node) => node.props.accessibilityLabel === t('composer.ask.menuLabel'));
    const promptChip = findPressable(view, (node) => node.props.accessibilityLabel === '/prompt:deploy');
    const attachBtn = findPressable(view, (node) => node.props.accessibilityLabel === t('phone.composer.attach'));
    const micBtn = findPressable(view, (node) => node.props.testID === 'composer-voice-mic');
    const stopBtn = findPressable(view, (node) => node.props.accessibilityLabel === t('phone.composer.stop'));
    const queueBtn = findPressable(view, (node) => node.props.accessibilityLabel === t('queue.add'));

    const toggleSlop = normalizeHitSlop(panelToggle.props.hitSlop);
    const askSlop = normalizeHitSlop(askPill.props.hitSlop);
    const promptSlop = normalizeHitSlop(promptChip.props.hitSlop);
    const attachSlop = normalizeHitSlop(attachBtn.props.hitSlop);
    const micSlop = normalizeHitSlop(micBtn.props.hitSlop);
    const stopSlop = normalizeHitSlop(stopBtn.props.hitSlop);
    const queueSlop = normalizeHitSlop(queueBtn.props.hitSlop);

    // SessionPanel bottom must not spill into Composer top controls.
    expect(toggleSlop.bottom + askSlop.top).toBeLessThanOrEqual(barPaddingTop);
    for (const tab of tabs) {
      const tabSlop = normalizeHitSlop(tab.props.hitSlop);
      expect(tabSlop.bottom + promptSlop.top).toBeLessThanOrEqual(barPaddingTop);
    }

    // One-tap saved prompt chips must not spill into askRow above, attach/field below, or sibling prompt chips.
    expect(askSlop.bottom + promptSlop.top).toBeLessThanOrEqual(barGap);
    expect(promptSlop.bottom + attachSlop.top).toBeLessThanOrEqual(barGap);
    expect(promptSlop.left + promptSlop.right).toBeLessThanOrEqual(promptsGap);

    // Mic, stop (abort run), and queue/send (submit) inside field must not overlap horizontally or spill out of field vertically.
    expect(micSlop.right + stopSlop.left).toBeLessThanOrEqual(fieldGap);
    expect(stopSlop.right + queueSlop.left).toBeLessThanOrEqual(fieldGap);
    expect(micSlop.top).toBeLessThanOrEqual(fieldPaddingTop);
    expect(stopSlop.top).toBeLessThanOrEqual(fieldPaddingTop);
    expect(queueSlop.top).toBeLessThanOrEqual(fieldPaddingTop);
  });

  it('prevents wrapped compact setting chips in the expanded panel from overlapping vertically across rows', () => {
    const view = mountDock(true);

    const chips = view.root.findAll(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityRole === 'button' && node.props.accessibilityState?.selected === false,
    );
    expect(chips.length).toBeGreaterThanOrEqual(4);

    // Find the flexWrap container holding the setting chips.
    const chipsContainer = view.root.find((node) => {
      const style = StyleSheet.flatten(node.props.style);
      return style?.flexWrap === 'wrap' && style?.flexDirection === 'row';
    });
    const chipsGap = numeric(StyleSheet.flatten(chipsContainer.props.style).gap);

    for (const chip of chips) {
      const slop = normalizeHitSlop(chip.props.hitSlop);
      expect(slop.top + slop.bottom).toBeLessThanOrEqual(chipsGap);
    }
  });
});

import type { LogEntry } from '@/api/types';
import {
  extractMobileSpeakableText,
  findFinalMobileAssistantEntry,
  isMobileReadingAloud,
  setTestMobileTtsDriver,
  speakMobileAnswer,
  stopMobileReadAloud,
  subscribeMobileReadAloud,
} from '@/lib/read-aloud';
import { parseVoiceApprovalCommand } from '@/lib/voice-approval';
import { createMobileVoiceSettings, parseMobileVoiceSettings } from '@/lib/voice-settings';

describe('MC-292 mobile voice approval and read-aloud', () => {
  afterEach(() => {
    setTestMobileTtsDriver(undefined);
  });

  it('accepts exact short allow/deny words in ko/en/ja/zh and rejects sentences', () => {
    for (const word of ['허용', '허용.', '승인!', 'allow', 'Allow!', 'approve', 'yes', '許可', '承認', 'はい', '允许', '批准', '同意']) {
      expect(parseVoiceApprovalCommand(word)).toBe('allow');
    }
    for (const word of ['거절', '거절.', '거부', 'deny', 'Deny?', 'reject', 'no', '拒否', '却下', 'いいえ', '拒绝', '驳回']) {
      expect(parseVoiceApprovalCommand(word)).toBe('deny');
    }
    for (const phrase of ['', '   ', '지금 허용해줘', 'please allow this', '허용 거절', 'maybe later', 'allow all files']) {
      expect(parseVoiceApprovalCommand(phrase)).toBeNull();
    }
  });

  it('persists mobile readAloud preference (off by default)', async () => {
    let saved: string | null = null;
    const store = {
      getItemAsync: async () => saved,
      setItemAsync: async (_k: string, v: string) => {
        saved = v;
      },
      deleteItemAsync: async () => {
        saved = null;
      },
    };
    expect(parseMobileVoiceSettings(null)).toEqual({ readAloud: false });
    expect(parseMobileVoiceSettings('{"readAloud":true}')).toEqual({ readAloud: true });
    expect(parseMobileVoiceSettings('not-json')).toEqual({ readAloud: false });

    const settings = createMobileVoiceSettings(store);
    await settings.ready;
    expect(settings.get()).toEqual({ readAloud: false });
    await settings.setReadAloud(true);
    expect(settings.get()).toEqual({ readAloud: true });
    expect(saved).toBe('{"readAloud":true}');
  });

  it('strips code blocks and speaks only the final assistant answer', () => {
    const entries: LogEntry[] = [
      { id: 'u1', kind: 'user', text: '테스트해줘', timestamp: '2026-01-01T00:00:00Z' },
      { id: 'a1', kind: 'assistant', text: '```sh\nnpm test\n```\n**모든 테스트**가 통과했습니다.', timestamp: '2026-01-01T00:00:01Z' },
    ];
    const final = findFinalMobileAssistantEntry(entries);
    expect(final?.id).toBe('a1');
    expect(extractMobileSpeakableText(final!.text)).toBe('모든 테스트가 통과했습니다.');

    let onEndCb: (() => void) | null = null;
    const speak = jest.fn((_text: string, _lang: string, onEnd: () => void) => {
      onEndCb = onEnd;
    });
    const stop = jest.fn();
    setTestMobileTtsDriver({ speak, stop });
    const states: boolean[] = [];
    const unsub = subscribeMobileReadAloud(() => states.push(isMobileReadingAloud()));

    expect(speakMobileAnswer(final!.text, 'ko')).toBe(true);
    expect(isMobileReadingAloud()).toBe(true);
    expect(speak).toHaveBeenCalledWith('모든 테스트가 통과했습니다.', 'ko-KR', expect.any(Function));

    stopMobileReadAloud();
    expect(stop).toHaveBeenCalled();
    expect(isMobileReadingAloud()).toBe(false);

    expect(speakMobileAnswer('Done!', 'en')).toBe(true);
    expect(isMobileReadingAloud()).toBe(true);
    (onEndCb as (() => void) | null)?.();
    expect(isMobileReadingAloud()).toBe(false);

    unsub();
    expect(states).toEqual([true, false, true, false]);
  });
});

import { afterEach, describe, expect, it, vi } from 'vitest';
import type { LogEntry } from '../store/models';
import {
  extractSpeakableText,
  findFinalAssistantEntry,
  isReadingAloud,
  setTestSpeechSynthesisDriver,
  speakAnswer,
  stopReadAloud,
  subscribeReadAloud,
} from './readAloud';
import {
  HANDS_FREE_SILENCE_MS,
  hasWebSpeechFailedForSession,
  isWebSpeechSessionFatalError,
  markWebSpeechFailedForSession,
  parseLanguagePackMissingError,
  resetWebSpeechSessionFailure,
  resolveVoiceLanguage,
} from './voiceModel';

describe('MC-292 desktop voice helpers', () => {
  afterEach(() => {
    resetWebSpeechSessionFailure();
    setTestSpeechSynthesisDriver(undefined);
  });

  it('classifies Windows Web Speech fatal errors and remembers session failure', () => {
    expect(isWebSpeechSessionFatalError('network')).toBe(true);
    expect(isWebSpeechSessionFatalError('not-allowed')).toBe(true);
    expect(isWebSpeechSessionFatalError('service-not-allowed')).toBe(true);
    expect(isWebSpeechSessionFatalError('no-speech')).toBe(false);
    expect(isWebSpeechSessionFatalError('aborted')).toBe(false);

    expect(hasWebSpeechFailedForSession()).toBe(false);
    markWebSpeechFailedForSession();
    expect(hasWebSpeechFailedForSession()).toBe(true);
    resetWebSpeechSessionFailure();
    expect(hasWebSpeechFailedForSession()).toBe(false);
  });

  it('parses native Windows missing language-pack errors', () => {
    expect(parseLanguagePackMissingError('language-pack-missing:ko-KR')).toBe('ko-KR');
    expect(parseLanguagePackMissingError('language-pack-missing:ja-JP')).toBe('ja-JP');
    expect(parseLanguagePackMissingError('language-pack-missing:')).toBeNull();
    expect(parseLanguagePackMissingError('windows-speech: unknown')).toBeNull();
    expect(parseLanguagePackMissingError(undefined)).toBeNull();
  });

  it('resolves voice language from explicit setting or falls back to app language', () => {
    expect(resolveVoiceLanguage('ja-JP', 'ko')).toBe('ja-JP');
    expect(resolveVoiceLanguage('auto', 'en')).toBe('en-US');
    expect(resolveVoiceLanguage(undefined, 'zh')).toBe('zh-CN');
    expect(resolveVoiceLanguage('', 'ko')).toBe('ko-KR');
    expect(HANDS_FREE_SILENCE_MS).toBe(1500);
  });

  it('strips markdown and fenced code blocks for read-aloud prose', () => {
    const md = [
      '## 완료 요약',
      '- **빌드**가 [통과](https://example.com)했습니다.',
      '```ts',
      'const secret = 123;',
      '```',
      '`VoiceInput.tsx`를 확인하세요.',
    ].join('\n');
    expect(extractSpeakableText(md)).toBe('완료 요약 빌드가 통과했습니다. VoiceInput.tsx를 확인하세요.');
  });

  it('finds only the final assistant answer from the latest turn', () => {
    const logs: LogEntry[] = [
      { id: 'u1', kind: 'user', text: '질문 1', timestamp: '2026-01-01T00:00:00Z' },
      { id: 'a1', kind: 'assistant', text: '이전 답변', timestamp: '2026-01-01T00:00:01Z' },
      { id: 'u2', kind: 'user', text: '질문 2', timestamp: '2026-01-01T00:00:02Z' },
      {
        id: 't1',
        kind: 'assistant',
        text: '',
        timestamp: '2026-01-01T00:00:03Z',
        activity: { id: 'act1', provider: 'claude', kind: 'tool', state: 'completed', summary: 'read' },
      },
      { id: 'a2', kind: 'assistant', text: '최종 답변입니다.', timestamp: '2026-01-01T00:00:04Z' },
    ];
    expect(findFinalAssistantEntry(logs)?.id).toBe('a2');

    const onlyUserTurn: LogEntry[] = [
      ...logs,
      { id: 'u3', kind: 'user', text: '새 질문', timestamp: '2026-01-01T00:00:05Z' },
    ];
    expect(findFinalAssistantEntry(onlyUserTurn)).toBeNull();
  });

  it('reads a Codex final answer, not the commentary before or after it (MC-326)', () => {
    const at = '2026-01-01T00:00:00Z';
    const logs: LogEntry[] = [
      { id: 'u', kind: 'user', text: 'fix it', timestamp: at },
      { id: 'c1', kind: 'assistant', text: 'Looking at the tests.', timestamp: at, phase: 'commentary' },
      { id: 'f', kind: 'assistant', text: 'Fixed both tests.', timestamp: at, phase: 'finalAnswer' },
      { id: 'c2', kind: 'assistant', text: 'Cleaning up.', timestamp: at, phase: 'commentary' },
    ];
    expect(findFinalAssistantEntry(logs)?.id).toBe('f');
    const withoutFinal = logs.filter((entry) => entry.id !== 'f');
    expect(findFinalAssistantEntry(withoutFinal)?.id).toBe('c2');
    const partial: LogEntry[] = [...withoutFinal.slice(0, 2), { id: 'p', kind: 'assistant', text: 'Half done.', timestamp: at, phase: 'partialAnswer' }, logs[3]!];
    expect(findFinalAssistantEntry(partial)?.id).toBe('p');
  });

  it('tracks speaking state and stops cleanly through speechSynthesis driver', () => {
    let finish: (() => void) | null = null;
    const cancel = vi.fn();
    const speak = vi.fn((_text: string, _lang: string, onEnd: () => void) => {
      finish = onEnd;
      return true;
    });
    setTestSpeechSynthesisDriver({ speak, cancel });
    const changes: boolean[] = [];
    const unsub = subscribeReadAloud(() => changes.push(isReadingAloud()));

    expect(speakAnswer('**테스트** 답변입니다.', 'ko-KR')).toBe(true);
    expect(isReadingAloud()).toBe(true);
    expect(speak).toHaveBeenCalledWith('테스트 답변입니다.', 'ko-KR', expect.any(Function));

    stopReadAloud();
    expect(cancel).toHaveBeenCalled();
    expect(isReadingAloud()).toBe(false);

    expect(speakAnswer('두 번째 답변', 'en-US')).toBe(true);
    expect(isReadingAloud()).toBe(true);
    (finish as (() => void) | null)?.();
    expect(isReadingAloud()).toBe(false);

    unsub();
    expect(changes).toEqual([true, false, true, false]);
  });

  it('stops a pane\'s own answer only, and ignores the late end of a cancelled answer (MC-292)', () => {
    const ends: Array<() => void> = [];
    const cancel = vi.fn();
    setTestSpeechSynthesisDriver({ speak: (_text, _lang, onEnd) => { ends.push(onEnd); return true; }, cancel });

    expect(speakAnswer('first answer', 'en-US', 'pane-a')).toBe(true);
    cancel.mockClear();
    stopReadAloud('pane-b');
    expect(cancel).not.toHaveBeenCalled();
    expect(isReadingAloud()).toBe(true);

    // pane-b's answer replaces pane-a's; pane-a's cancelled utterance ends late and leaves pane-b's reading.
    expect(speakAnswer('second answer', 'en-US', 'pane-b')).toBe(true);
    ends[0]?.();
    expect(isReadingAloud()).toBe(true);
    stopReadAloud('pane-a');
    expect(isReadingAloud()).toBe(true);
    stopReadAloud('pane-b');
    expect(isReadingAloud()).toBe(false);

    expect(speakAnswer('third answer', 'en-US', 'pane-a')).toBe(true);
    stopReadAloud();
    expect(isReadingAloud()).toBe(false);
  });
});

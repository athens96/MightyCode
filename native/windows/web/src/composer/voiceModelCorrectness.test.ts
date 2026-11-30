import { describe, expect, it, vi } from 'vitest';
import { createVoiceController, PTT_HOLD_THRESHOLD_MS, type VoicePhase } from './voiceModel';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe('createVoiceController web fallback edge cases', () => {
  it('stops web recording immediately when PTT is released while startWeb is pending', async () => {
    const startWebDeferred = deferred<boolean>();
    const phases: VoicePhase[] = [];
    const stopWeb = vi.fn();

    const controller = createVoiceController({
      getLanguage: () => 'en-US',
      getDisabled: () => false,
      fetchHints: async () => [],
      fetchNativeAvailable: async () => false,
      startNative: async () => ({ started: false }),
      stopNative: async () => {},
      startWeb: () => startWebDeferred.promise,
      stopWeb,
      onPhaseChange: (p) => phases.push(p),
      onLevel: () => {},
      onPartial: () => {},
      onDictated: () => {},
      onError: () => {},
      onPermissionDenied: () => {},
      onClearErrors: () => {},
      onResetVisuals: () => {},
    });

    const startPromise = controller.startVoice();
    await Promise.resolve();
    await Promise.resolve();
    expect(controller.isStarting()).toBe(true);

    // User releases Push-to-Talk while getUserMedia / startWeb is still pending.
    controller.releasePushToTalk(PTT_HOLD_THRESHOLD_MS + 50);

    startWebDeferred.resolve(true);
    await startPromise;

    expect(stopWeb).toHaveBeenCalledTimes(1);
    expect(stopWeb).toHaveBeenCalledWith(false);
    expect(controller.getPhase()).toBe('transcribing');
    expect(phases).not.toContain('recording');
  });

  it('cancels web recording and stays idle when Escape/cancel arrives while startWeb is pending', async () => {
    const startWebDeferred = deferred<boolean>();
    const stopWeb = vi.fn();

    const controller = createVoiceController({
      getLanguage: () => 'en-US',
      getDisabled: () => false,
      fetchHints: async () => [],
      fetchNativeAvailable: async () => false,
      startNative: async () => ({ started: false }),
      stopNative: async () => {},
      startWeb: () => startWebDeferred.promise,
      stopWeb,
      onPhaseChange: () => {},
      onLevel: () => {},
      onPartial: () => {},
      onDictated: () => {},
      onError: () => {},
      onPermissionDenied: () => {},
      onClearErrors: () => {},
      onResetVisuals: () => {},
    });

    const startPromise = controller.startVoice();
    await Promise.resolve();
    await Promise.resolve();

    controller.stopVoice(true);
    expect(controller.getPhase()).toBe('idle');

    startWebDeferred.resolve(true);
    await startPromise;

    expect(stopWeb).toHaveBeenCalledWith(true);
    expect(controller.getPhase()).toBe('idle');
  });

  it('recovers cleanly to idle when startWeb rejects', async () => {
    const controller = createVoiceController({
      getLanguage: () => 'en-US',
      getDisabled: () => false,
      fetchHints: async () => [],
      fetchNativeAvailable: async () => false,
      startNative: async () => ({ started: false }),
      stopNative: async () => {},
      startWeb: async () => {
        throw new Error('mic permission failure');
      },
      stopWeb: () => {},
      onPhaseChange: () => {},
      onLevel: () => {},
      onPartial: () => {},
      onDictated: () => {},
      onError: () => {},
      onPermissionDenied: () => {},
      onClearErrors: () => {},
      onResetVisuals: () => {},
    });

    await expect(controller.startVoice()).resolves.toBeUndefined();
    expect(controller.getPhase()).toBe('idle');
    expect(controller.isStarting()).toBe(false);
  });
});

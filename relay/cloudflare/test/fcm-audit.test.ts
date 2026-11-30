import { describe, expect, it, vi } from 'vitest';
import { webCryptoRs256, workerFcmSender } from '../src/fcm.ts';

describe('Cloudflare FCM signer recovery and secret parsing', () => {
  it('disables FCM cleanly when FCM_SERVICE_ACCOUNT is empty or malformed JSON', () => {
    const logs: string[] = [];
    expect(workerFcmSender('', (l) => logs.push(l))).toBeNull();
    expect(workerFcmSender('{not-json', (l) => logs.push(l))).toBeNull();
    expect(logs.some((l) => l.includes('service account unreadable'))).toBe(true);
  });

  it('does not permanently cache a rejected CryptoKey import promise', async () => {
    const signer = webCryptoRs256();
    const fakePem = '-----BEGIN PRIVATE KEY-----\nMII=\n-----END PRIVATE KEY-----';
    const importSpy = vi.spyOn(crypto.subtle, 'importKey');
    const signSpy = vi.spyOn(crypto.subtle, 'sign');
    try {
      importSpy.mockRejectedValueOnce(new Error('transient import error'));
      await expect(signer('hello', fakePem)).rejects.toThrow('transient import error');

      const fakeKey = {} as CryptoKey;
      importSpy.mockResolvedValueOnce(fakeKey);
      signSpy.mockResolvedValueOnce(new Uint8Array([1, 2, 3]).buffer);

      const sig = await signer('hello', fakePem);
      expect(sig).toBe('AQID');
      expect(importSpy).toHaveBeenCalledTimes(2);
    } finally {
      importSpy.mockRestore();
      signSpy.mockRestore();
    }
  });
});

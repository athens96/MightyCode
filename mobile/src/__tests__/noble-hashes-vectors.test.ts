import { taskKey, type GlanceTask } from '@/lib/glance/model';
import { pushKey } from '@/lib/push/seal';

// Fixed answers computed with Node's crypto (OpenSSL), not @noble/hashes, so an update of @noble/hashes that changes a byte fails here.
// The push key must match the one the computer seals with, and a widget's task key must stay what the widget stored.
describe('@noble/hashes known answers', () => {
  it('derives the push key as HKDF-SHA256 over the device token hash', () => {
    const hex = Array.from(pushKey('device-token-vector', 'client-id-vector'), (b) => b.toString(16).padStart(2, '0')).join('');
    expect(hex).toBe('300df4ca4888b15200393109b2b612a228e2f38c59dd86f46898ead2b16da73a');
  });

  it('keys a widget task with HMAC-SHA256', () => {
    const task = { hostId: 'host-1', pairedAt: '2026-12-01T00:00:00Z', kind: 'session', id: 'pane-7' } as GlanceTask;
    expect(taskKey('salt-vector', task)).toBe('RbIhXT0aHkWRa-asgs2wsfZouBXDuzpY8QS20xN3OyI');
  });
});

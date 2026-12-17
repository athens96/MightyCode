import { createClient, type RelayChannel } from '@/api/client';
import { parseRerunPreview } from '@/lib/bots';

/** MC-441: the phone's yes to a 다시 실행 preview sends back the version of the job the preview showed, so the desktop refuses a job
 *  that changed while the check was open instead of running what the person did not see. */
describe('a rerun carries the version its preview showed (MC-441)', () => {
  it('reads the version from the desktop preview', () => {
    expect(parseRerunPreview({ name: 'Receipts', what: 'Sort', same: true, changes: [], blocked: [], version: 'a1b2c3' })?.version).toBe('a1b2c3');
    expect(parseRerunPreview({ name: 'Receipts', what: 'Sort', same: true, changes: [], blocked: [] })?.version).toBeUndefined();
  });

  it('sends it with the rerun only', async () => {
    const calls: { path: string; body?: unknown }[] = [];
    const channel: RelayChannel = {
      request: (_method, path, body) => {
        calls.push({ path, body });
        return Promise.resolve({ status: 200, body: { protocol: 1, ok: true } });
      },
      onNotify: () => () => undefined,
    };
    const client = createClient(channel);
    await client.botReport('r1', 'rerun', undefined, 'a1b2c3');
    await client.botReport('r1', 'rerun');
    await client.botReport('r1', 'read', undefined, 'a1b2c3');
    expect(calls).toEqual([
      { path: '/m1/bot-reports/r1/rerun', body: { version: 'a1b2c3' } },
      { path: '/m1/bot-reports/r1/rerun', body: {} },
      { path: '/m1/bot-reports/r1/read', body: {} },
    ]);
  });
});

import { closeHostClient, probeHost } from '@/api/client';
import { RelayError } from '@/api/relay/transport';
import { DEVICE_TOKEN_PREFIX, HOST_CLIENT_ID_PREFIX, PAIRING_KEY_PREFIX } from '@/lib/host-secrets';
import type { PairingPayload } from '@/lib/pairing';
import { hostLeaseOptions, useHostsStore } from '@/store/hosts';

/** What a pairing leaves on the phone, and what is left of it once it ends (the keychain, the index file, the tunnel). */
const mockItems = new Map<string, string>();
const mockFiles = new Map<string, string>();
const mockForgetControlKey = jest.fn(async (_context: { hostId: string }) => undefined);

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async (key: string) => mockItems.get(key) ?? null),
  setItemAsync: jest.fn(async (key: string, value: string) => void mockItems.set(key, value)),
  deleteItemAsync: jest.fn(async (key: string) => void mockItems.delete(key)),
}));
jest.mock('expo-file-system', () => {
  class MockFile {
    readonly uri: string;
    constructor(...parts: string[]) {
      this.uri = parts.join('/');
    }
    get exists(): boolean {
      return mockFiles.has(this.uri);
    }
    create(): void {
      mockFiles.set(this.uri, '');
    }
    write(text: string): void {
      mockFiles.set(this.uri, text);
    }
    async text(): Promise<string> {
      return mockFiles.get(this.uri) ?? '';
    }
    delete(): void {
      mockFiles.delete(this.uri);
    }
    moveSync(to: MockFile): void {
      mockFiles.set(to.uri, mockFiles.get(this.uri) ?? '');
      mockFiles.delete(this.uri);
    }
  }
  return { File: MockFile, Paths: { document: 'mock-doc' } };
});
jest.mock('@/api/client', () => ({
  ...jest.requireActual('@/api/client'),
  closeHostClient: jest.fn(),
  probeHost: jest.fn(),
}));
jest.mock('@/lib/screen-share/control-key', () => ({
  ...jest.requireActual('@/lib/screen-share/control-key'),
  forgetControlKey: (context: { hostId: string }) => mockForgetControlKey(context),
}));

const payload = (serverId: string): PairingPayload => ({
  serverId,
  relayUrl: 'wss://relay.example.invalid',
  hostPublicKeyB64: 'AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8',
  pairingKey: `key-of-${serverId}`,
  name: serverId,
});
const pair = (serverId: string, deviceToken?: string) =>
  useHostsStore.getState().addHost(payload(serverId), { hostId: 'h', appVersion: '1', deviceToken });
const storedFor = (id: string) => [...mockItems.keys()].filter((key) => key.endsWith(id)).sort();
const indexed = (): Array<{ id: string }> => JSON.parse(mockFiles.get('mock-doc/hosts.v2.index.json') ?? '[]');

beforeEach(() => {
  mockItems.clear();
  mockFiles.clear();
  jest.clearAllMocks();
  useHostsStore.setState({ hosts: [], keys: {}, tokens: {}, clientIds: {}, clientId: 'install-id', status: {} });
});

describe('pairing', () => {
  it('keeps only the token of a host that issued one, and no secret in the index file', async () => {
    await pair('mac', 'token-1');
    expect(mockItems.get(`${DEVICE_TOKEN_PREFIX}mac`)).toBe('token-1');
    expect(mockItems.has(`${PAIRING_KEY_PREFIX}mac`)).toBe(false);
    expect(useHostsStore.getState().tokens).toEqual({ mac: 'token-1' });
    expect(useHostsStore.getState().keys).toEqual({});
    const index = mockFiles.get('mock-doc/hosts.v2.index.json')!;
    expect(index).not.toContain('token-1');
    expect(index).not.toContain('key-of-mac');
  });

  it('again with the same host replaces its entry and secret and closes the old tunnel', async () => {
    await pair('mac', 'token-1');
    await pair('pc', 'token-pc');
    jest.mocked(closeHostClient).mockClear();
    await pair('mac');
    expect(useHostsStore.getState().hosts.map((host) => host.id)).toEqual(['pc', 'mac']);
    expect(indexed().map((host) => host.id)).toEqual(['pc', 'mac']);
    expect(storedFor('mac')).toEqual([`${PAIRING_KEY_PREFIX}mac`]);
    expect(useHostsStore.getState().tokens).toEqual({ pc: 'token-pc' });
    expect(useHostsStore.getState().keys).toEqual({ mac: 'key-of-mac' });
    expect(closeHostClient).toHaveBeenCalledWith('mac');
  });

  it('drops the pairing key once a live tunnel is handed a token', async () => {
    await pair('mac');
    await hostLeaseOptions('mac').onDeviceToken?.('token-2');
    expect(storedFor('mac')).toEqual([`${DEVICE_TOKEN_PREFIX}mac`]);
    expect(useHostsStore.getState().tokens).toEqual({ mac: 'token-2' });
    expect(useHostsStore.getState().keys).toEqual({});
  });

  it('gives a tunnel that waited for the pairing key the token the one before it was handed', async () => {
    await pair('mac');
    const options = hostLeaseOptions('mac');
    const dialled = { clientId: 'install-id', pairingKey: 'key-of-mac' };
    const first = await options.authorize!(dialled);
    expect(first.auth).toEqual(dialled);
    const second = options.authorize!(dialled);
    await options.onDeviceToken?.('token-3');
    first.release();
    const lease = await second;
    lease.release();
    expect(lease.auth).toEqual({ clientId: 'install-id', deviceToken: 'token-3' });
  });
});

describe('the end of a pairing', () => {
  it('leaves nothing of a removed host on the phone, and the others as they were', async () => {
    await pair('mac', 'token-1');
    await pair('pc');
    await useHostsStore.getState().mintClientIdFor('mac');
    expect(storedFor('mac')).toEqual([`${HOST_CLIENT_ID_PREFIX}mac`, `${DEVICE_TOKEN_PREFIX}mac`].sort());
    jest.mocked(closeHostClient).mockClear();

    await useHostsStore.getState().removeHost('mac');

    expect(storedFor('mac')).toEqual([]);
    expect(storedFor('pc')).toEqual([`${PAIRING_KEY_PREFIX}pc`]);
    expect(indexed().map((host) => host.id)).toEqual(['pc']);
    expect(useHostsStore.getState().keys).toEqual({ pc: 'key-of-pc' });
    expect(useHostsStore.getState().tokens).toEqual({});
    expect(useHostsStore.getState().clientIds).toEqual({});
    expect(closeHostClient).toHaveBeenCalledWith('mac');
    expect(mockForgetControlKey.mock.calls.map(([context]) => context.hostId)).toEqual(['mac']);
  });

  it('forgets the secret a host refused for good, keeping the entry to be paired again', async () => {
    await pair('mac', 'token-1');
    jest.mocked(probeHost).mockRejectedValue(new RelayError('device-revoked'));
    await useHostsStore.getState().refreshReachability('mac');
    expect(storedFor('mac')).toEqual([]);
    expect(useHostsStore.getState().tokens).toEqual({});
    expect(useHostsStore.getState().hosts.map((host) => host.id)).toEqual(['mac']);
    expect(useHostsStore.getState().status['mac']?.reachability).toBe('unauthorized');
  });

  it.each(['host-offline', 'relay-unreachable', 'timeout', 'device-limit', 'protocol'] as const)('keeps the secret after %s', async (failure) => {
    await pair('mac', 'token-1');
    jest.mocked(probeHost).mockRejectedValue(new RelayError(failure));
    await useHostsStore.getState().refreshReachability('mac');
    expect(storedFor('mac')).toEqual([`${DEVICE_TOKEN_PREFIX}mac`]);
    expect(useHostsStore.getState().tokens).toEqual({ mac: 'token-1' });
  });

  it('shows a host whose secret is gone from the keychain as one to pair again', async () => {
    await pair('mac', 'token-1');
    await pair('pc', 'token-pc');
    mockItems.delete(`${DEVICE_TOKEN_PREFIX}mac`);
    await useHostsStore.getState().load({ probe: false });
    const { hosts, status, tokens } = useHostsStore.getState();
    expect(hosts.map((host) => host.id)).toEqual(['mac', 'pc']);
    expect(status['mac']?.reachability).toBe('unauthorized');
    expect(status['pc']).toBeUndefined();
    expect(tokens).toEqual({ pc: 'token-pc' });
  });
});

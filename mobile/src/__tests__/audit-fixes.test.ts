import {
  DIRECTION_CLIENT_TO_HOST,
  DIRECTION_HOST_TO_CLIENT,
  RelayCipher,
  deriveSessionKey,
  fromBase64,
  generateHandshakeNonce,
  generateKeyPair,
  toBase64,
} from '@/api/relay/crypto';
import { RelayConnection, type RelaySocket } from '@/api/relay/transport';
import { probeHost } from '@/api/client';

class MockSocket implements RelaySocket {
  binaryType = 'arraybuffer';
  readyState = 0;
  onopen: ((event: unknown) => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onerror: ((event: unknown) => void) | null = null;
  onclose: ((event: { code?: number; reason?: string }) => void) | null = null;
  sent: Array<string | ArrayBuffer | ArrayBufferView> = [];
  closed = false;
  throwOnSend = false;

  send(data: string | ArrayBuffer | ArrayBufferView): void {
    if (this.throwOnSend) throw new Error('socket send failed');
    this.sent.push(data);
  }

  close(): void {
    this.closed = true;
    this.readyState = 3;
  }

  open(): void {
    this.readyState = 1;
    this.onopen?.({});
  }

  deliver(data: string | Uint8Array): void {
    this.onmessage?.({ data });
  }
}

describe('mobile relay transport & probeHost audit fixes', () => {
  it('holds authLease across connection.close() until async onDeviceToken finishes persisting', async () => {
    const hostKeys = generateKeyPair();
    const socket = new MockSocket();
    let leaseReleased = false;
    let resolveStore!: () => void;
    const storePromise = new Promise<void>((resolve) => {
      resolveStore = resolve;
    });

    const conn = new RelayConnection(
      {
        serverId: 'srv-1',
        relayUrl: 'wss://relay.example.test/ws',
        hostPublicKeyB64: toBase64(hostKeys.publicKey),
        pairingKey: 'pair-secret',
        clientId: 'phone-1',
      },
      {
        autoReconnect: false,
        createSocket: () => socket,
        authorize: async (auth) => ({
          auth,
          release: () => {
            leaseReleased = true;
          },
        }),
        onDeviceToken: () => storePromise,
      },
    );

    try {
      const readyPromise = conn.ready();
      socket.open();
      const hello = JSON.parse(socket.sent[0] as string) as { clientKey: string; nonce: string };
      const serverNonce = generateHandshakeNonce();
      const sessionKey = deriveSessionKey({
        secretKey: hostKeys.secretKey,
        peerPublicKey: fromBase64(hello.clientKey),
        clientNonce: fromBase64(hello.nonce),
        serverNonce,
      });
      const hostCipher = new RelayCipher(sessionKey, DIRECTION_HOST_TO_CLIENT, DIRECTION_CLIENT_TO_HOST);

      socket.deliver(
        JSON.stringify({
          type: 'ready',
          serverKey: toBase64(hostKeys.publicKey),
          nonce: toBase64(serverNonce),
        }),
      );
      await Promise.resolve();
      await Promise.resolve();
      expect(socket.sent.length).toBe(2);

      const authOk = hostCipher.sealJson({
        type: 'auth_ok',
        hostName: 'Mac',
        hostId: 'host-1',
        appVersion: '0.6.7',
        deviceToken: 'tok-fresh-1234',
      });
      socket.deliver(authOk);

      await readyPromise;
      // Simulates probeHost()'s finally { connection.close() } immediately after ready().
      conn.close();
      expect(leaseReleased).toBe(false);

      resolveStore();
      await Promise.resolve();
      await Promise.resolve();
      expect(leaseReleased).toBe(true);
    } finally {
      conn.close();
    }
  });

  it('releases authLease when socket.send throws synchronously during authenticate', async () => {
    const hostKeys = generateKeyPair();
    const socket = new MockSocket();
    let leaseReleased = false;

    const conn = new RelayConnection(
      {
        serverId: 'srv-2',
        relayUrl: 'wss://relay.example.test/ws',
        hostPublicKeyB64: toBase64(hostKeys.publicKey),
        pairingKey: 'pair-secret',
        clientId: 'phone-2',
      },
      {
        autoReconnect: false,
        createSocket: () => socket,
        authorize: async (auth) => ({
          auth,
          release: () => {
            leaseReleased = true;
          },
        }),
      },
    );

    try {
      const readyPromise = conn.ready();
      socket.open();
      socket.throwOnSend = true;
      socket.deliver(
        JSON.stringify({
          type: 'ready',
          serverKey: toBase64(hostKeys.publicKey),
          nonce: toBase64(generateHandshakeNonce()),
        }),
      );

      await expect(readyPromise).rejects.toBeDefined();
      expect(leaseReleased).toBe(true);
    } finally {
      conn.close();
    }
  });

  it('clears timeout timers for queued requests when the connection closes', async () => {
    jest.useFakeTimers();
    try {
      const hostKeys = generateKeyPair();
      const socket = new MockSocket();
      const conn = new RelayConnection(
        {
          serverId: 'srv-3',
          relayUrl: 'wss://relay.example.test/ws',
          hostPublicKeyB64: toBase64(hostKeys.publicKey),
          pairingKey: 'pair-secret',
        },
        { autoReconnect: false, createSocket: () => socket },
      );

      const req = conn.request('GET', '/m1/state');
      conn.close();
      await expect(req).rejects.toBeDefined();
      expect(jest.getTimerCount()).toBe(0);
    } finally {
      jest.useRealTimers();
    }
  });

  it('aborts probeHost immediately when AbortSignal fires', async () => {
    const hostKeys = generateKeyPair();
    const socket = new MockSocket();
    const controller = new AbortController();
    const originalWs = (globalThis as { WebSocket?: unknown }).WebSocket;
    (globalThis as { WebSocket?: unknown }).WebSocket = function () {
      return socket;
    };
    try {
      const probing = probeHost(
        {
          serverId: 'srv-4',
          relayUrl: 'wss://relay.example.test/ws',
          hostPublicKeyB64: toBase64(hostKeys.publicKey),
          pairingKey: 'pair-secret',
        },
        { signal: controller.signal },
      );

      controller.abort();
      await expect(probing).rejects.toBeDefined();
      expect(socket.closed).toBe(true);
    } finally {
      (globalThis as { WebSocket?: unknown }).WebSocket = originalWs;
    }
  });
});

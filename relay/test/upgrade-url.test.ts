import { createConnection } from 'node:net';
import { afterEach, describe, expect, it } from 'vitest';
import { startRelay, type RelayHandle } from '../src/server.ts';

const relays: RelayHandle[] = [];

afterEach(async () => {
  while (relays.length > 0) {
    await relays.pop()!.close();
  }
});

describe('upgrade URL validation', () => {
  it('rejects a malformed WebSocket upgrade request target with 404 instead of crashing the relay', async () => {
    const relay = await startRelay({ host: '127.0.0.1', port: 0, logger: () => {} });
    relays.push(relay);

    const response = await new Promise<string>((resolve, reject) => {
      const sock = createConnection({ host: relay.host, port: relay.port }, () => {
        sock.write(
          'GET //[::1 HTTP/1.1\r\n' +
            `Host: ${relay.host}:${relay.port}\r\n` +
            'Connection: Upgrade\r\n' +
            'Upgrade: websocket\r\n' +
            'Sec-WebSocket-Version: 13\r\n' +
            'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n',
        );
      });
      let data = '';
      sock.setEncoding('utf8');
      sock.on('data', (chunk) => {
        data += chunk;
      });
      sock.on('end', () => resolve(data));
      sock.on('error', reject);
    });

    expect(response).toContain('HTTP/1.1 404');

    // Relay process must still be alive and serving /healthz.
    const health = await fetch(`http://${relay.host}:${relay.port}/healthz`);
    expect(health.status).toBe(200);
    expect(await health.text()).toBe('ok');
  });
});

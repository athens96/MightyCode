/**
 * Test harnesses for the Cloudflare Worker relay:
 * - `startWorker`: runs the full Worker under `wrangler dev` (local workerd) for wire parity tests.
 * - `createHubHarness` / `MockDurableObjectState`: drives `Hub` directly with persisted WebSocket
 *   attachments, DO storage alarms (`setAlarm`/`getAlarm`/`deleteAlarm`) and simulated hibernation.
 */

import { spawn, type ChildProcess } from 'node:child_process';
import { rmSync } from 'node:fs';
import { createServer, type AddressInfo } from 'node:net';
import { join } from 'node:path';

export interface LocalWorker {
  readonly base: string;
  /** Stops the process; the persisted state stays for another `startWorker` on the same folder. */
  stop(): Promise<void>;
}

/** A loopback port no socket is bound to now, as the OS hands one out. */
async function freePort(): Promise<number> {
  const server = createServer();
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => resolve());
  });
  const { port } = server.address() as AddressInfo;
  await new Promise<void>((resolve) => server.close(() => resolve()));
  return port;
}

/**
 * `wrangler dev` with `vars` and Durable Object state in `state`, once it says it is ready on its port and /healthz answers.
 *
 * MC-262: a port picked at random could be one an earlier worker still serves (this file's, or another file's started with other
 * vars). That worker answered /healthz before this one failed to bind, so a test spoke to it: `push store limits` got
 * 503 `push-unavailable` from a worker without the FCM secret. The port now comes from the OS, and a worker counts as started only
 * when its own output names that port; one that lost the port in the moment between the two exits, and is started again.
 */
export async function startWorker(state: string, vars: Record<string, string>): Promise<LocalWorker> {
  for (let attempt = 1; ; attempt++) {
    const started = await startOn(await freePort(), state, vars);
    if (started.worker !== null) return started.worker;
    if (!started.portTaken || attempt === 3) throw new Error(`wrangler dev did not start:\n${started.output}`);
  }
}

// The process groups of the workers still running. Each is detached so `stop` can end Wrangler and workerd together, which also
// means Ctrl+C on the test run no longer reaches them: the run ends them itself when it is interrupted or exits.
const liveGroups = new Set<number>();
let cleanupInstalled = false;

function killLiveGroups(): void {
  for (const group of liveGroups) {
    try { process.kill(group, 'SIGKILL'); } catch { /* already gone */ }
  }
  liveGroups.clear();
}

function installCleanup(): void {
  if (cleanupInstalled || process.platform === 'win32') return;
  cleanupInstalled = true;
  process.once('exit', killLiveGroups);
  for (const name of ['SIGINT', 'SIGTERM', 'SIGHUP'] as const) {
    process.once(name, () => {
      killLiveGroups();
      // Let the signal end the process as it would have without this handler.
      process.kill(process.pid, name);
    });
  }
}

async function startOn(
  port: number,
  state: string,
  vars: Record<string, string>,
): Promise<{ worker: LocalWorker | null; portTaken: boolean; output: string }> {
  const base = `127.0.0.1:${port}`;
  const varArgs = Object.entries(vars).flatMap(([key, value]) => ['--var', `${key}:${value}`]);
  const worker: ChildProcess = spawn(
    'npx',
    ['wrangler', 'dev', '--ip', '127.0.0.1', '--port', String(port), '--persist-to', state, '--show-interactive-dev-session=false', ...varArgs],
    { detached: process.platform !== 'win32', cwd: join(import.meta.dirname, '..'), env: { ...process.env, WRANGLER_SEND_METRICS: 'false', CI: '1' }, stdio: ['ignore', 'pipe', 'pipe'] },
  );
  if (worker.pid && process.platform !== 'win32') {
    installCleanup();
    liveGroups.add(-worker.pid);
  }
  let output = '';
  worker.stdout?.on('data', (chunk: Buffer) => { output += chunk.toString(); });
  worker.stderr?.on('data', (chunk: Buffer) => { output += chunk.toString(); });
  const exited = new Promise<void>((resolve) => worker.once('exit', () => resolve()));
  // npx starts Wrangler and workerd as descendants. Stop only the group we created.
  const stop = async (): Promise<void> => {
    if (!worker.pid || worker.exitCode !== null || worker.signalCode !== null) return;
    if (process.platform === 'win32') {
      const task = spawn('taskkill', ['/pid', String(worker.pid), '/T', '/F'], { stdio: 'ignore' });
      await new Promise<void>((resolve) => {
        task.once('error', () => { worker.kill(); resolve(); });
        task.once('exit', () => resolve());
      });
      return;
    }
    const group = -worker.pid;
    const signal = (name: NodeJS.Signals | 0): boolean => {
      try { return process.kill(group, name); }
      catch (error) { if ((error as NodeJS.ErrnoException).code !== 'ESRCH') throw error; return false; }
    };
    try {
      if (!signal('SIGTERM')) return;
      const until = Date.now() + 5000;
      while (signal(0)) {
        if (Date.now() >= until) { signal('SIGKILL'); break; }
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
    } finally {
      liveGroups.delete(group);
    }
  };
  const deadline = Date.now() + 90_000;
  for (;;) {
    if (worker.exitCode !== null || worker.signalCode !== null) {
      return { worker: null, portTaken: output.includes('Address already in use'), output };
    }
    if (output.includes(`Ready on http://${base}`)) {
      try {
        if ((await fetch(`http://${base}/healthz`)).status === 200) break;
      } catch {
        // not answering yet
      }
    }
    if (Date.now() > deadline) {
      await stop();
      return { worker: null, portTaken: false, output };
    }
    await Promise.race([exited, new Promise((resolve) => setTimeout(resolve, 300))]);
  }
  return {
    worker: {
      base,
      stop,
    },
    portTaken: false,
    output,
  };
}

// --- Durable Object alarm & hibernation unit harness -------------------------

/** Minimal Cloudflare hibernatable WebSocket double with structured-cloned attachments. */
export class MockWebSocket {
  readyState = 1;
  accepted = false;
  readonly sent: Array<string | ArrayBuffer> = [];
  closed: { readonly code: number | undefined; readonly reason: string | undefined } | null = null;
  peer: MockWebSocket | null = null;
  #attachment: unknown = null;

  accept(): void {
    this.accepted = true;
  }

  send(data: string | ArrayBuffer): void {
    if (this.readyState !== 1) throw new Error('WebSocket is not open');
    this.sent.push(data);
  }

  close(code?: number, reason?: string): void {
    if (this.readyState === 3) return;
    this.readyState = 3;
    this.closed = { code, reason };
  }

  serializeAttachment(value: unknown): void {
    this.#attachment = value === undefined || value === null ? null : structuredClone(value);
  }

  deserializeAttachment(): unknown {
    return this.#attachment === null ? null : structuredClone(this.#attachment);
  }
}

/** Durable Object storage double implementing `getAlarm`, `setAlarm`, and `deleteAlarm`. */
export class MockDurableObjectStorage {
  alarmTime: number | null = null;
  readonly setAlarmCalls: number[] = [];
  deleteAlarmCalls = 0;

  async getAlarm(): Promise<number | null> {
    return this.alarmTime;
  }

  async setAlarm(scheduledTime: number | Date): Promise<void> {
    const ms = scheduledTime instanceof Date ? scheduledTime.getTime() : scheduledTime;
    this.alarmTime = ms;
    this.setAlarmCalls.push(ms);
  }

  async deleteAlarm(): Promise<void> {
    this.alarmTime = null;
    this.deleteAlarmCalls += 1;
  }
}

/** Durable Object state double supporting WebSocket hibernation tags, attachments, and alarms. */
export class MockDurableObjectState {
  readonly storage = new MockDurableObjectStorage();
  readonly #sockets = new Map<MockWebSocket, string[]>();

  acceptWebSocket(ws: WebSocket, tags: string[] = []): void {
    const mock = ws as unknown as MockWebSocket;
    mock.accept();
    this.#sockets.set(mock, [...tags]);
  }

  getWebSockets(tag?: string): WebSocket[] {
    const result: WebSocket[] = [];
    for (const [ws, tags] of this.#sockets) {
      if (tag === undefined || tags.includes(tag)) {
        result.push(ws as unknown as WebSocket);
      }
    }
    return result;
  }

  getTags(ws: WebSocket | MockWebSocket): string[] {
    return [...(this.#sockets.get(ws as unknown as MockWebSocket) ?? [])];
  }

  /**
   * Fires the currently scheduled alarm against `target` (e.g. a fresh `Hub` instance after
   * simulated hibernation). Mirrors Cloudflare's runtime by clearing the stored alarm before
   * invoking `target.alarm()`. Returns false if no alarm was scheduled.
   */
  async fireAlarm(target: { alarm(): Promise<void> }): Promise<boolean> {
    if (this.storage.alarmTime === null) return false;
    this.storage.alarmTime = null;
    await target.alarm();
    return true;
  }
}

/**
 * Installs Workers-specific globals (`WebSocketPair`, `WebSocket.READY_STATE_OPEN`, 101 `Response`)
 * for driving `Hub` in Node Vitest, returning a restore function.
 */
export function installWorkersGlobals(): () => void {
  const g = globalThis as Record<string, unknown>;
  const origPair = g['WebSocketPair'];
  const origResponse = globalThis.Response;
  const origWebSocket = g['WebSocket'] as Record<string, unknown> | undefined;
  const origReadyStateOpen = origWebSocket?.['READY_STATE_OPEN'];

  class MockWebSocketPair {
    0: MockWebSocket;
    1: MockWebSocket;
    constructor() {
      const client = new MockWebSocket();
      const server = new MockWebSocket();
      client.peer = server;
      server.peer = client;
      this[0] = client;
      this[1] = server;
    }
  }

  class WorkersResponse extends origResponse {
    override readonly webSocket: WebSocket | null;
    constructor(body?: BodyInit | null, init?: ResponseInit & { webSocket?: WebSocket | null }) {
      if (init?.status === 101) {
        super(null, { status: 200 });
        Object.defineProperty(this, 'status', { value: 101, configurable: true });
        this.webSocket = init.webSocket ?? null;
      } else {
        super(body, init);
        this.webSocket = null;
      }
    }
  }

  g['WebSocketPair'] = MockWebSocketPair;
  g['Response'] = WorkersResponse;
  if (origWebSocket !== undefined) {
    origWebSocket['READY_STATE_OPEN'] = 1;
  } else {
    g['WebSocket'] = { READY_STATE_OPEN: 1 };
  }

  return () => {
    if (origPair === undefined) delete g['WebSocketPair'];
    else g['WebSocketPair'] = origPair;
    g['Response'] = origResponse;
    if (origWebSocket !== undefined) {
      if (origReadyStateOpen === undefined) delete origWebSocket['READY_STATE_OPEN'];
      else origWebSocket['READY_STATE_OPEN'] = origReadyStateOpen;
    } else {
      delete g['WebSocket'];
    }
  };
}

/**
 * Removes a test's wrangler state folder, best effort: `wrangler dev` leaves its `workerd` child writing the Durable Object's
 * storage (alarms, hibernation) for a moment after it was stopped, so the folder can still be filling while it is removed (ENOTEMPTY
 * on CI). Retried, then left to the system's temp cleanup; never fails the suite after its tests passed.
 */
export function removeState(state: string): void {
  try {
    rmSync(state, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  } catch {
    // A temporary folder the OS clears anyway.
  }
}

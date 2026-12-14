// MC-173. Opt-in, headless iOS simulator check, never runs a user's app or uses the default device set.
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const exec = promisify(execFile);
const fixture = 'local.fixture.pair';
const builder = fileURLToPath(new URL('./build.sh', import.meta.url));

export function choosePhone(runtimes) {
  const available = runtimes.filter(r => r.isAvailable && r.platform === 'iOS' &&
    /^com\.apple\.CoreSimulator\.SimRuntime\.iOS-\d+(?:-\d+)*$/.test(r.identifier) &&
    parseInt(r.version, 10) >= 16);
  available.sort((a, b) => b.version.localeCompare(a.version, 'en', { numeric: true }));
  for (const runtime of available) {
    const phones = (runtime.supportedDeviceTypes ?? []).filter(d => d.productFamily === 'iPhone' &&
      /^com\.apple\.CoreSimulator\.SimDeviceType\.iPhone-[a-z0-9-]+$/i.test(d.identifier));
    const phone = phones.find(d => d.name === 'iPhone 17e') ?? phones[0];
    if (phone) return { runtime: runtime.identifier, phone: phone.identifier };
  }
  throw new Error('Xcode needs an available iPhone simulator runtime (iOS 16 or newer).');
}

async function run(file, args, { timeout, signal, env }) {
  const { stdout } = await exec(file, args, { timeout, signal, killSignal: 'SIGKILL', env });
  return stdout.trim();
}

// The CLI accepts no device, app, command or output path. Tests supply a fake command.
export async function checkPairing({ command = run, waitMs = 15_000, signal } = {}) {
  const start = performance.now();
  const output = realpathSync(mkdtempSync(join(tmpdir(), 'mighty-pair-')));
  const work = join(output, 'work');
  const devices = join(work, 'Devices');
  mkdirSync(devices, { recursive: true });
  const sim = (args, timeout = 30_000) => {
    // On Ctrl+C finish reading the ID from create, then clean up even if boot was interrupted.
    const cleanup = args[0] === 'shutdown' || args[0] === 'delete';
    if (!cleanup) signal?.throwIfAborted();
    return command('/usr/bin/xcrun', ['simctl', '--set', devices, ...args], {
      timeout, signal: cleanup || args[0] === 'create' ? undefined : signal,
    });
  };
  let id;
  let report;
  try {
    const target = choosePhone(JSON.parse(await sim(['list', 'runtimes', '--json'])).runtimes);
    const app = await command('/bin/bash', [builder], { timeout: 120_000, signal, env: { ...process.env, TMPDIR: work } });
    const created = await sim(['create', 'Pair component MC-173', target.phone, target.runtime]);
    if (!/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i.test(created)) throw new Error('Invalid new simulator ID');
    id = created;
    await sim(['bootstatus', id, '-b'], 120_000);
    await sim(['install', id, app]);
    const data = realpathSync(await sim(['get_app_container', id, fixture, 'data']));
    if (!data.startsWith(join(devices, id, 'data') + '/')) throw new Error('Unexpected fixture container');
    const marker = join(data, 'Documents', 'pair-ready');
    if (existsSync(marker)) throw new Error('Stale pairing marker');
    const launch = performance.now();
    await sim(['launch', id, fixture], 15_000);
    while (!existsSync(marker)) {
      if (performance.now() - launch >= waitMs) throw new Error('Timed out waiting for the offline pairing screen');
      await sleep(50, undefined, { signal });
    }
    if (readFileSync(marker, 'utf8') !== 'pair') throw new Error('Invalid pairing marker');
    const readyMs = Math.round(performance.now() - launch);
    const screenshot = join(output, 'pair.png');
    await sim(['io', id, 'screenshot', screenshot]);
    const captured = performance.now();
    const png = readFileSync(screenshot);
    if (png.length < 45 || png.subarray(-12).toString('hex') !== '0000000049454e44ae426082' ||
        png.toString('hex', 0, 8) !== '89504e470d0a1a0a' ||
        png.toString('ascii', 12, 16) !== 'IHDR' || png.readUInt32BE(16) === 0 || png.readUInt32BE(20) === 0) {
      throw new Error('Invalid simulator screenshot');
    }
    report = {
      ...target, fixture, readyMs, capturedMs: Math.round(captured - launch), totalMs: Math.round(captured - start),
      screenshot: 'pair.png', sha256: createHash('sha256').update(png).digest('hex'),
    };
  } finally {
    if (id) {
      // A timed out boot may have left a shut-down device. Only delete our new UDID.
      await sim(['shutdown', id]).catch(() => {});
      await sim(['delete', id]);
    }
    rmSync(report ? work : output, { recursive: true, force: true });
  }
  writeFileSync(join(output, 'report.json'), JSON.stringify(report, null, 2) + '\n');
  return { output, ...report };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv.length !== 2) throw new Error('Usage: node scripts/pair-simulator/check.mjs');
  if (process.platform !== 'darwin') throw new Error('The offline pairing check needs Xcode on macOS.');
  const controller = new AbortController();
  process.once('SIGINT', () => controller.abort());
  process.once('SIGTERM', () => controller.abort());
  console.log(JSON.stringify(await checkPairing({ signal: controller.signal }), null, 2));
}

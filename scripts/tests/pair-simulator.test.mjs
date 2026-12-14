// No Xcode or attached phone is needed. The fake commands exercise the same check as the opt-in Mac run.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { checkPairing, choosePhone } from '../pair-simulator/check.mjs';

const id = 'F10047BA-1627-404C-A1B7-5FB26A446D12';
const phone = { productFamily: 'iPhone', name: 'iPhone 17e', identifier: 'com.apple.CoreSimulator.SimDeviceType.iPhone-17e' };
const runtime = {
  platform: 'iOS', isAvailable: true, version: '27.2', identifier: 'com.apple.CoreSimulator.SimRuntime.iOS-27-2',
  supportedDeviceTypes: [phone],
};

test('picks an installed iOS phone runtime, excludes incompatible devices and unavailable runtimes', () => {
  const other = [
    { ...runtime, isAvailable: false, version: '28' },
    { ...runtime, platform: 'tvOS' },
    { ...runtime, version: '15' },
    { ...runtime, supportedDeviceTypes: [{ ...phone, productFamily: 'iPad' }] },
  ];
  assert.throws(() => choosePhone(other), /iPhone simulator runtime/);
  const old = { ...runtime, version: '27.1', identifier: 'com.apple.CoreSimulator.SimRuntime.iOS-27-1' };
  assert.deepEqual(choosePhone([...other, old, runtime]), { phone: phone.identifier, runtime: runtime.identifier });
});

function setup(t, condition = '') {
  const calls = [];
  let devices;
  let output;
  t.after(() => {
    if (output) rmSync(output, { recursive: true, force: true });
  });
  async function command(file, args, { timeout, env, signal }) {
    signal?.throwIfAborted();
    assert.ok(timeout > 0 && timeout <= 120_000);
    if (file === '/bin/bash') {
      assert.match(args[0], /pair-simulator\/build.sh$/);
      assert.equal(env.TMPDIR, dirname(devices));
      return join(env.TMPDIR, 'PairFixture.app');
    }
    assert.equal(file, '/usr/bin/xcrun');
    assert.deepEqual(args.slice(0, 2), ['simctl', '--set']);
    devices ??= args[2];
    assert.equal(args[2], devices);
    assert.match(devices, /\/mighty-pair-[^/]+\/work\/Devices$/);
    output ??= dirname(dirname(devices));
    const [action, ...params] = args.slice(3);
    calls.push(action);
    if (action === 'list') {
      assert.deepEqual(params, ['runtimes', '--json']);
      return JSON.stringify({ runtimes: [runtime] });
    }
    if (action === 'create') return condition === 'badId' ? 'all' : id;
    assert.equal(params[0], id);
    const data = join(devices, id, 'data', 'Containers', 'App');
    const marker = join(data, 'Documents', 'pair-ready');
    if (action === 'get_app_container') {
      if (condition === 'outside') return output;
      mkdirSync(dirname(marker), { recursive: true });
      if (condition === 'stale') writeFileSync(marker, 'pair');
      return data;
    }
    if (action === 'launch') {
      assert.equal(params[1], 'local.fixture.pair');
      if (condition !== 'timeout') writeFileSync(marker, condition === 'invalid' ? 'error' : 'pair');
    }
    if (action === 'io') {
      assert.deepEqual(params.slice(1), ['screenshot', join(output, 'pair.png')]);
      const png = readFileSync(new URL('../../docs/pair-simulator.png', import.meta.url));
      writeFileSync(params[2], condition === 'truncated' ? png.subarray(0, 128) : png);
    }
  }
  return { command, calls, output: () => output };
}

test('only captures after the fresh marker and removes its own device and build', async t => {
  const fake = setup(t);
  const { output, ...report } = await checkPairing({ command: fake.command });
  assert.deepEqual(fake.calls, ['list', 'create', 'bootstatus', 'install', 'get_app_container', 'launch', 'io', 'shutdown', 'delete']);
  assert.ok(existsSync(join(output, report.screenshot)));
  assert.match(report.sha256, /^[a-f0-9]{64}$/);
  assert.ok(report.totalMs >= report.capturedMs && report.capturedMs >= report.readyMs);
  assert.equal(existsSync(join(output, 'work')), false);
  assert.deepEqual(JSON.parse(readFileSync(join(output, 'report.json'))), report);
});

for (const [condition, expected] of [
  ['badId', /Invalid new simulator ID/], ['outside', /Unexpected fixture container/], ['stale', /Stale/],
  ['invalid', /Invalid pairing marker/], ['timeout', /Timed out/], ['truncated', /Invalid simulator screenshot/],
]) {
  test('rejects ' + condition + ' and leaves no success report', async t => {
    const fake = setup(t, condition);
    await assert.rejects(checkPairing({ command: fake.command, waitMs: 0 }), expected);
    assert.equal(fake.calls.includes('io'), condition === 'truncated');
    assert.deepEqual(fake.calls.slice(-2), condition === 'badId' ? ['list', 'create'] : ['shutdown', 'delete']);
    assert.equal(existsSync(join(fake.output(), 'report.json')), false);
    assert.equal(existsSync(join(fake.output(), 'work')), false);
  });
}

test('cancellation during creation still cleans up that device without booting it', async t => {
  const fake = setup(t);
  const controller = new AbortController();
  async function command(...args) {
    const result = await fake.command(...args);
    if (result === id) controller.abort();
    return result;
  }
  await assert.rejects(checkPairing({ command, signal: controller.signal }), { name: 'AbortError' });
  assert.deepEqual(fake.calls, ['list', 'create', 'shutdown', 'delete']);
  assert.equal(existsSync(fake.output()), false);
});

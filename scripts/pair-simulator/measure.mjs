import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { getEncoding } from 'js-tiktoken';
import { execFileSync } from 'node:child_process';
import { setTimeout as sleep } from 'node:timers/promises';
import { existsSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';

const device = process.argv[2];
const bundleId = 'local.fixture.pair';
const sim = (...args) => execFileSync('xcrun', ['simctl', ...args], { encoding: 'utf8' });
const devices = Object.values(JSON.parse(sim('list', 'devices', 'booted', '-j')).devices).flat();
if (devices.length !== 1 || devices[0].udid !== device || devices[0].name !== 'Pair component MC-173') {
  throw Error('Expected only the dedicated Pair component MC-173 simulator');
}
const ready = resolve(sim('get_app_container', device, bundleId, 'data').trim(), 'Documents/pair-ready');
const enc = getEncoding('o200k_base');
const count = obj => enc.encode(JSON.stringify(obj)).length;
for (const bin of ['mcp-server-mobile', 'mobilebuildmcp']) {
  const mobile = bin === 'mcp-server-mobile';
  const client = new Client({ name: 'compare', version: '1' });
  let tokens = 0;
  rmSync(ready, { force: true });
  const start = performance.now();
  async function call(name, args = {}) {
    const request = { name, arguments: args };
    const response = await client.callTool(request);
    tokens += count(request) + count(response);
    console.log(name, Math.round(performance.now() - start), tokens);
    if (response.isError) throw Error(name);
  }
  try {
    await client.connect(new StdioClientTransport({
      command: resolve('node_modules/.bin', bin),
      args: mobile ? [] : ['mcp'],
      env: {
        MOBILEMCP_DISABLE_TELEMETRY: '1',
        DO_NOT_TRACK: '1',
        MOBILEBUILDMCP_SENTRY_DISABLED: 'true',
        SENTRY_DISABLED: 'true',
        CI: '1',
        MOBILEBUILDMCP_ENABLED_WORKFLOWS: 'simulator,ui-automation',
      },
    }));
    if (mobile) {
      await call('mobile_launch_app', { device, packageName: bundleId });
    } else {
      await call('session_set_defaults', { simulatorId: device, bundleId, persist: false });
      await call('launch_app_sim');
    }
    while (!existsSync(ready)) {
      if (performance.now() - start > 15000) throw Error('Pair screen not ready');
      await sleep(50);
    }
    console.log(bin, 'ready (ms)', Math.round(performance.now() - start));
    sim('io', device, 'screenshot', bin + '.png');
    console.log(bin, 'captured (ms)', Math.round(performance.now() - start), 'tokens', tokens);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  } finally {
    await client.close();
    try { sim('terminate', device, bundleId); } catch {}
  }
}

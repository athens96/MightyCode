// Opt-in MC-167/355 integration fixture. Only the Rust test launches Chrome for Testing, through the actual private proxy.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, createPublicKey } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:https';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';

assert.equal(process.platform, 'darwin');
assert.ok(process.env.MIGHTY_CHROME_FOR_TESTING, 'Set MIGHTY_CHROME_FOR_TESTING to the test browser in ~/.agent-browser/browsers');
const origin = 'https://preview-fixture.test';
const temp = mkdtempSync(join(tmpdir(), 'mighty-site-fixture-'));
const observations = new Map();
const paths = [];
const cookies = new Map();

// Failure in the page alone is insufficient. The local server also checks that it did not receive a handshake.
async function sockets(report) {
  async function test(name) {
    if (!(name in self)) return 'unavailable';
    try {
      const scheme = name === 'WebTransport' ? 'https' : 'wss';
      const socket = new self[name](scheme + '://preview-fixture.test/socket');
      if (name === 'WebSocket') {
        return await new Promise(resolve => {
          socket.onerror = () => resolve('blocked');
          socket.onopen = () => resolve('open');
        });
      }
      socket.closed?.catch(() => {});
      await (socket.opened || socket.ready);
      return 'open';
    } catch { return 'blocked'; }
  }
  report(await Promise.all(['WebSocket', 'WebSocketStream', 'WebTransport'].map(test)));
}

const frame = scope => JSON.stringify('<script>(' + sockets + ')(v=>parent.postMessage(["' + scope + '",v],"*"))</script>').replaceAll('<', '\\u003c');
const page = [
  '<!doctype html><script>',
  'const record = entry => fetch("/report?d=" + encodeURIComponent(JSON.stringify(entry)));',
  'onmessage = e => record(e.data);',
  'new Worker("/worker.js").onmessage = onmessage;',
  'for (const [isolate,source] of [[true,' + frame('sandbox') + '],[false,' + frame('frame') + ']]) {',
  '  const child = document.createElement("iframe");',
  '  if (isolate) child.sandbox = "allow-scripts";',
  '  child.srcdoc = source; document.documentElement.append(child);',
  '}',
  'const post = name => fetch("/" + name,{method:"POST",body:"fixture"}).then(r=>record([name,r.status]),()=>record([name,"blocked"]));',
  'post("approved").then(()=>post("denied"));',
  'fetch("/redirect").then(r=>record(["redirect",r.status]),()=>record(["redirect","blocked"]));',
  'const popup = window.open("/popup","_blank"); setTimeout(()=>record(["popup",!popup || popup.closed]),500);',
  '(' + sockets + ')(v=>record(["main",v]));',
  '</script>',
].join('\n');

const signal = name => writeFileSync(join(temp, name), '');
function handle(request, response) {
  const url = new URL(request.url, origin);
  const path = url.pathname;
  paths.push(request.method + ' ' + path);
  if (path === '/start') {
    response.writeHead(200, {
      'Content-Type': 'text/html', 'Content-Encoding': 'gzip', 'Content-Security-Policy': "object-src 'none'",
      'Set-Cookie': ['first=one; Path=/; Secure; HttpOnly; Max-Age=300', 'second=two; Path=/; Secure; HttpOnly; Max-Age=300'],
    });
    return response.end(gzipSync(page));
  }
  if (path === '/worker.js') {
    response.writeHead(200, {'Content-Type': 'text/javascript'});
    return response.end('(' + sockets + ')(v=>postMessage(["worker",v]))');
  }
  if (path === '/report') {
    const [scope, result] = JSON.parse(url.searchParams.get('d'));
    observations.set(scope, result);
    if (observations.size === 8) signal('start');
  }
  if (path === '/redirect') response.writeHead(302, {Location: 'https://never-allowed.test/destination'});
  if (path === '/restart' || path === '/elsewhere') {
    cookies.set(path, request.headers.cookie || '');
    signal(path.slice(1));
  }
  response.end('ok');
}

let server;
try {
  execFileSync('/usr/bin/openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-subj', '/CN=preview-fixture.test',
    '-days', '1', '-keyout', 'local.key', '-out', 'local.crt'], {cwd: temp, stdio: 'ignore'});
  const cert = readFileSync(join(temp, 'local.crt'));
  const spki = createPublicKey(cert).export({type: 'spki', format: 'der'});
  server = createServer({cert, key: readFileSync(join(temp, 'local.key'))}, handle);
  server.on('upgrade', (_, socket) => { paths.push('UPGRADE'); socket.destroy(); });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const child = spawn('cargo', ['test', '-p', 'mightycode', '--bin', 'MightyCode', 'preview::sites::tests::offline_site_browser', '--', '--ignored', '--exact'], {
    cwd: new URL('../../../../', import.meta.url), stdio: 'inherit',
    env: {...process.env, MIGHTY_PREVIEW_MARKERS: temp, MIGHTY_PREVIEW_PORT: String(server.address().port),
      MIGHTY_PREVIEW_SPKI: createHash('sha256').update(spki).digest('base64')},
  });
  const [code] = await once(child, 'exit');
  assert.equal(code, 0);
  assert.equal(observations.get('approved'), 200);
  assert.equal(observations.get('denied'), 'blocked');
  assert.equal(observations.get('redirect'), 'blocked');
  assert.equal(observations.get('popup'), true);
  for (const scope of ['main','frame','sandbox','worker']) {
    const values = observations.get(scope);
    assert.equal(values?.length, 3, scope);
    assert.equal(values[0], 'blocked', scope);
    assert.ok(values.every(v => v === 'blocked' || v === 'unavailable'), scope);
  }
  assert.deepEqual(paths.filter(p => p.startsWith('POST ')), ['POST /approved']);
  assert.ok(!paths.some(p => p === 'UPGRADE' || p.includes('/socket') || p.includes('/popup')));
  assert.match(cookies.get('/restart'), /first=one/);
  assert.match(cookies.get('/restart'), /second=two/);
  assert.equal(cookies.get('/elsewhere'), '');
  console.log('Verified site isolation, login persistence, consent, navigation and socket restrictions in Chrome for Testing.');
} finally {
  server?.close();
  server?.closeAllConnections();
  rmSync(temp, {recursive:true,force:true});
}

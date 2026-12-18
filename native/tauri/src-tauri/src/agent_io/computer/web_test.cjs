// MC-408. Embedded by the host and run once per confirmed scenario. Only stdin carries data.
'use strict';

const { isAbsolute } = require('node:path');
const { createServer } = require('node:net');
const { once } = require('node:events');
const { setTimeout: delay } = require('node:timers/promises');
const { readFileSync } = require('node:fs');

const staticAssets = new Set(['Image', 'Font', 'Stylesheet', 'Media', 'Manifest', 'Script']);
const roles = ['button', 'link', 'checkbox', 'tab', 'radio'];
const hidden = /[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]/u;
const sensitive = /pass.?(word|code|phrase)|passwd|secret|token|webauthn|api.?key|private.?key|credit.?card|card.?number|cc-|cvc|cvv|one.?time|(?:verification|security|login).?code|(?:^|[^a-z])(?:otp|totp|pin|2fa|pwd)(?:code|field|input|$|[^a-z])|비밀번호|암호|인증.?번호|인증.?코드|パスワード|認証コード|密码|密碼|验证码|驗證碼/i;
const privateValue = /^(?:\d{4,8}|(?:\d[ -]?){13,19})$|(?:^|\s)(?:bearer\s|sk-|gh[pousr]_|github_pat_|AKIA|eyJ)[\w.-]{8,}/i;
const restricted = 'Only the approved development server is allowed.';
const unsafe = 'Only ordinary text fields are allowed. Sensitive input and file access are blocked.';
const blocked = 'Popups, downloads, file choosers and dialogs are blocked.';

// Source line breaks, tabs and no-break spaces show as one space. Match a name or a text as the page shows it, in any case
// (CSS text-transform changes the accessible name but not the DOM text).
function spaced(value) {
  return value.replace(/[\t\n\r\f \u00a0]+/g, ' ');
}

function shown(value, exact) {
  const pattern = spaced(value).replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/ /g, '\\s+');
  // No u flag: Playwright's selector parser misreads a u-flagged pattern that holds a quote and '>>'.
  return new RegExp(exact ? '^\\s*' + pattern + '\\s*$' : pattern, 'i');
}

function invisible(value) {
  return hidden.test(value.replace(/([^\s\p{C}])[\ufe0e\ufe0f]/gu, '$1'));
}

function plain(value) {
  return typeof value === 'string' && value && value.trim() === value &&
    [...value].length <= 160 && !invisible(value);
}

function allowedStep(step) {
  if (!step || typeof step !== 'object') return false;
  const count = Object.keys(step).length;
  switch (step.action) {
    case 'inspect': return count === 1;
    case 'expectText': return count === 2 && plain(step.text);
    case 'fill': return count === 3 && plain(step.label) && plain(step.value);
    case 'click': return count === 3 && roles.includes(step.role) && plain(step.name);
    default: return false;
  }
}

function sameSite(raw, site) {
  try {
    const url = new URL(raw);
    return url.protocol === site.protocol && url.origin === site.origin && !url.username && !url.password;
  } catch { return false; }
}

// Chrome's proxy denies even traffic outside page interception (including speculative connections).
// Only the approved scheme, host and port, plus its matching development socket, bypass it.
function launchArgs(site, port) {
  const origin = site.protocol + '//' + site.hostname + ':' + (site.port || (site.protocol === 'https:' ? 443 : 80));
  return [
    '--disable-quic', '--force-webrtc-ip-handling-policy=disable_non_proxied_udp',
    '--disable-notifications', '--disable-geolocation',
    '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE ' + (site.hostname === '[::1]' ? '::1' : site.hostname),
    '--proxy-server=http://127.0.0.1:' + port,
    '--proxy-bypass-list=<-loopback>;' + origin + ';' + origin.replace(/^http/, 'ws'),
  ];
}

// Bound decoded bytes, even for chunked bodies or highly compressed HTML.
async function documentBody(cdp, requestId) {
  const { stream: handle } = await cdp.send('Fetch.takeResponseBodyAsStream', { requestId });
  try {
    const bytes = Buffer.alloc(4 * 1024 * 1024);
    let used = 0;
    for (;;) {
      const part = await cdp.send('IO.read', { handle, size: 64 * 1024 });
      const chunk = Buffer.from(part.data, part.base64Encoded ? 'base64' : 'utf8');
      if (chunk.length > bytes.length - used) return null;
      used += chunk.copy(bytes, used);
      if (part.eof) return bytes.toString('base64', 0, used);
    }
  } finally {
    await cdp.send('IO.close', { handle });
  }
}

// Inspect every hop, including HTTP redirects. Add a sandbox to the document before its scripts run.
// Keep the server's own policies, cookies and TLS checks intact.
async function restrict(context, page, site, stop) {
  const cdp = await context.newCDPSession(page);
  const policy = "sandbox allow-scripts allow-forms allow-same-origin; form-action 'self'; " +
    "base-uri 'self'; frame-src 'none'; object-src 'none'; worker-src 'none'; connect-src 'self' " +
    site.origin.replace(/^http/, 'ws');
  async function paused({ requestId, request, resourceType, responseStatusCode, responseHeaders, responseErrorReason }) {
    const fail = reason => {
      if (reason) stop(reason);
      return cdp.send('Fetch.failRequest', { requestId, errorReason: 'BlockedByClient' });
    };
    // The page can still be useful with a blocked third-party font or image.
    if (!sameSite(request.url, site)) return fail(staticAssets.has(resourceType) ? null : restricted);
    if (responseErrorReason) return fail('The development page could not be loaded.');
    if (!responseStatusCode) return cdp.send('Fetch.continueRequest', { requestId });
    if (responseHeaders.some(h => h.name.toLowerCase() === 'content-disposition' && /attachment/i.test(h.value))) {
      return fail(blocked);
    }
    if (responseStatusCode >= 400) return fail('The development page returned HTTP ' + responseStatusCode + '.');
    if (responseStatusCode >= 300) {
      const location = responseHeaders.find(h => h.name.toLowerCase() === 'location');
      if (!location || !sameSite(new URL(location.value, request.url).href, site)) return fail(restricted);
      return cdp.send('Fetch.continueRequest', { requestId });
    }
    // Chrome may ignore edits in continueResponse. Fulfill the decoded body with the sandbox in force.
    const body = await documentBody(cdp, requestId);
    if (body === null) return fail('The development document exceeds 4 MiB.');
    const headers = responseHeaders.filter(h => !/^(content-length|content-encoding|transfer-encoding)$/i.test(h.name));
    headers.push({ name: 'Content-Security-Policy', value: policy });
    return cdp.send('Fetch.fulfillRequest', { requestId, responseCode: responseStatusCode, responseHeaders: headers, body });
  }
  cdp.on('Fetch.requestPaused', event => paused(event).catch(() => stop(restricted)));
  await cdp.send('Fetch.enable', { patterns: [
    { urlPattern: '*', requestStage: 'Request' },
    { urlPattern: '*', resourceType: 'Document', requestStage: 'Response' },
  ] });
  context.on('page', popup => { stop(blocked); popup.close().catch(() => {}); });
  // An empty or srcdoc frame (a rich-text editor, an error overlay) loads nothing; frame-src 'none' refuses every other.
  page.on('framenavigated', frame => {
    if (frame.parentFrame() && ['about:blank', 'about:srcdoc'].includes(frame.url())) return;
    if (!sameSite(frame.url(), site)) stop(restricted);
  });
  cdp.on('Page.fileChooserOpened', () => stop(blocked));
  await cdp.send('Page.enable');
  await cdp.send('Page.setInterceptFileChooserDialog', { enabled: true, cancel: true });
  page.on('download', download => { stop(blocked); download.cancel().catch(() => {}); });
  page.on('dialog', dialog => { stop(blocked); dialog.dismiss().catch(() => {}); });
  return cdp;
}

const attributes = ['id', 'name', 'autocomplete', 'aria-label', 'placeholder', 'title', 'data-testid'];

function privateMetadata(value) {
  if (!value) return false;
  const words = value.normalize('NFKC').replace(/([a-z])([A-Z])/g, '$1 $2').replace(/([A-Z])([A-Z][a-z])/g, '$1 $2');
  return sensitive.test(value) || sensitive.test(words) || /^username$/i.test(value);
}

function privateField(type, values) {
  return ['password', 'file', 'hidden'].includes(type?.toLowerCase()) || values.some(privateMetadata);
}

// The layout tree gives rendered text in reading order without script source or input values.
// Exclude transparent subtrees and sensitive fields before joining with browser-computed accessible names.
async function screen(cdp) {
  const { documents, strings } = await cdp.send('DOMSnapshot.captureSnapshot', { computedStyles: ['opacity', 'visibility', 'display'] });
  const { layout, nodes } = documents[0];
  const excluded = new Set();
  const visible = new Set();
  const text = [];
  const blocks = [];
  let previous, bottom;
  for (const [i, index] of layout.nodeIndex.entries()) {
    const [opacity, visibility, display] = layout.styles[i];
    if (excluded.has(nodes.parentIndex[index]) || strings[opacity] === '0') {
      excluded.add(index);
      continue;
    }
    const tag = strings[nodes.nodeName[index]];
    // A line break has no width, so it would be skipped below and "Line one<br>Line two" read as "Line oneLine two".
    // The text after it joins the same paragraph after a space.
    if (tag === 'BR') {
      bottom = -Infinity;
      continue;
    }
    if (strings[visibility] !== 'visible' || layout.bounds[i][2] <= 0 || layout.bounds[i][3] <= 0) continue;
    // Inline formatting within a paragraph is contiguous. Separate blocks and controls never join.
    const parent = nodes.parentIndex[index];
    const inline = tag === '#text' || (strings[display] === 'inline' && !['A', 'LABEL', 'BR', 'INPUT'].includes(tag));
    blocks[index] = inline ? blocks[parent] ?? parent : index;
    if (!inline) previous = undefined;
    if (tag === 'INPUT' || tag === 'TEXTAREA') {
      const attrs = nodes.attributes[index];
      const field = new Map();
      for (let j = 0; j < attrs.length; j += 2) field.set(strings[attrs[j]], strings[attrs[j + 1]]);
      if (privateField(field.get('type'), attributes.map(key => field.get(key)))) continue;
    }
    visible.add(nodes.backendNodeId[index]);
    const part = layout.text[i] >= 0 ? spaced(strings[layout.text[i]]) : '';
    if (part) {
      const [, top, , height] = layout.bounds[i];
      // A fragment that starts below the last one is on the next line: the two are separate words.
      if (previous === blocks[index]) text[text.length - 1] += top >= bottom - 0.5 ? ' ' + part : part;
      else text.push(part);
      previous = blocks[index];
      bottom = top + height;
    }
  }
  return { visible, text };
}

async function inspect(cdp, budget) {
  const { visible, text } = await screen(cdp);
  const { nodes } = await cdp.send('Accessibility.getFullAXTree');
  const controls = [];
  for (const node of nodes) {
    if (node.ignored || !visible.has(node.backendDOMNodeId)) continue;
    const role = node.role?.value;
    if (role !== 'textbox' && role !== 'searchbox' && !roles.includes(role)) continue;
    const name = node.name?.value;
    if (!plain(name) || privateMetadata(name) || privateValue.test(name)) continue;
    if (Buffer.byteLength(JSON.stringify([...controls, { role, name }])) > budget / 2) break;
    controls.push({ role, name });
    if (controls.length === 24) break;
  }
  const safe = text.filter(part => !invisible(part) && !sensitive.test(part) && !privateValue.test(part));
  let summary = safe.join(' ').replace(/\s+/gu, ' ').trim().slice(0, 1800);
  while (Buffer.byteLength(JSON.stringify(summary)) > budget / 2) summary = summary.slice(0, Math.floor(summary.length * 0.8));
  return { text: summary.toWellFormed(), controls };
}

async function expectText(page, cdp, text) {
  const wanted = spaced(text).toLowerCase();
  const deadline = Date.now() + 3000;
  await page.getByText(shown(text, false)).filter({ visible: true }).first().waitFor();
  // getByText can also match a transparent element or a visible parent with hidden text.
  do {
    if ((await screen(cdp)).text.some(part => part.toLowerCase().includes(wanted))) return;
    await delay(100);
  } while (Date.now() < deadline);
  throw new Error();
}

// Playwright considers opacity:0 visible. Check the pinned handle in the utility world
// before focus or click, so a page cannot forge visibility or run a hidden focus handler.
function visibilityEngine() {
  const query = el => el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) ? el : null;
  return { query, queryAll: el => query(el) ? [el] : [] };
}

async function checkField(field, { label, value }) {
  const keys = ['type', 'role', ...attributes];
  const values = await Promise.all(keys.map(key => field.getAttribute(key)));
  const [rawType, role, ...metadata] = values;
  const type = (rawType || 'text').toLowerCase();
  const search = type === 'search' || role === 'searchbox' || /\bsearch\b|검색|検索|搜索|搜尋/i.test(label);
  if (privateValue.test(value) && !(search && /^\d{4,8}$/.test(value))) throw new Error(unsafe);
  if (!['text', 'search'].includes(type) || privateField(type, metadata)) throw new Error(unsafe);
  if (!await field.isEditable() || !await field.$('mightyVisible=target')) throw new Error();
  return Object.fromEntries(keys.map((key, index) => [key, values[index]]));
}

// These two fixed functions run in a separate JS world with native DOM accessors.
// Neither page-defined activeElement getters nor a later focus change can reroute the write.
function focusedElement() {
  let node = document.activeElement;
  while (node?.shadowRoot?.activeElement) node = node.shadowRoot.activeElement;
  return node;
}

function inputValue(attributes, value) {
  if (!(this instanceof HTMLInputElement || this instanceof HTMLTextAreaElement) ||
      this !== this.getRootNode().activeElement || !this.matches(':focus:enabled:read-write') ||
      !Object.entries(attributes).every(([key, expected]) => this.getAttribute(key) === expected)) return false;
  if (!this.checkVisibility({ opacityProperty: true, visibilityProperty: true }) ||
      (this.maxLength >= 0 && value.length > this.maxLength)) return null;
  // Use Chromium's native edit in this same synchronous focus check. A separate keyboard
  // command could reach a different field. Native editing also preserves change on blur.
  this.setSelectionRange(0, this.value.length);
  if (this !== this.getRootNode().activeElement) return false;
  return document.execCommand('insertText', false, value) || null;
}

async function fill(page, cdp, step) {
  if (privateMetadata(step.label) || sensitive.test(step.value) || privateValue.test(step.label)) throw new Error(unsafe);
  // Pin the checked node. A later replacement with the same label must never receive the value.
  const field = await page.getByLabel(shown(step.label, true)).and(page.locator('input, textarea')).elementHandle();
  await checkField(field, step);
  await field.focus();
  const metadata = await checkField(field, step);
  const { frameTree } = await cdp.send('Page.getFrameTree');
  const { executionContextId } = await cdp.send('Page.createIsolatedWorld', { frameId: frameTree.frame.id });
  const { result: active } = await cdp.send('Runtime.callFunctionOn', {
    executionContextId, functionDeclaration: focusedElement.toString(),
  });
  // Playwright checks the original handle in its utility world, even if labels changed on focus.
  if (!active.objectId || !await field.$(':scope:focus')) throw new Error(unsafe);
  const { result } = await cdp.send('Runtime.callFunctionOn', {
    objectId: active.objectId, functionDeclaration: inputValue.toString(),
    arguments: [{ value: metadata }, { value: step.value }], returnByValue: true,
  });
  if (result.value === false) throw new Error(unsafe);
  if (result.value !== true) throw new Error();
}

async function click(page, step, site) {
  const target = await page.getByRole(step.role, { name: shown(step.name, true) }).elementHandle();
  if (!await target.$('mightyVisible=target')) throw new Error();
  const link = await target.evaluate(el => {
    const a = el.closest('a');
    const form = el.form;
    return {
      href: a?.href || (el.hasAttribute('formaction') ? el.formAction : form?.action),
      target: a?.target || el.formTarget || form?.target,
      blocked: a?.hasAttribute('download') || el.type === 'file' || el.control?.type === 'file',
    };
  });
  if (link.blocked || (link.target && link.target.toLowerCase() !== '_self')) throw new Error(blocked);
  if (link.href && !sameSite(link.href, site)) throw new Error(restricted);
  await target.click();
}

async function run() {
  const results = [];
  let browser, proxy, failure, current, closing;
  let reason = 'Invalid development test request.';
  function stop(message) {
    if (closing || failure) return;
    failure = message;
    browser?.close().catch(() => {});
  }
  const timer = setTimeout(() => stop('The development test timed out.'), 20000);
  try {
    const request = JSON.parse(readFileSync(0, 'utf8'));
    const { playwright, url, steps } = request;
    const site = new URL(url);
    if (!isAbsolute(playwright) || !isAbsolute(request.browser) ||
        !['http:', 'https:'].includes(site.protocol) || !['localhost', '127.0.0.1', '[::1]'].includes(site.hostname) ||
        site.port === '0' || site.username || site.password || site.href !== url ||
        !Array.isArray(steps) || !steps.length || steps.length > 12 || !steps.every(allowedStep)) throw new Error();
    reason = 'Playwright requires Node.js 20 or later.';
    if (Number(process.versions.node.split('.')[0]) < 20) throw new Error();
    reason = 'Unable to start isolated Playwright. Check Settings → Components.';
    const { chromium, selectors } = require(playwright);
    await selectors.register('mightyVisible', visibilityEngine, { contentScript: true });
    proxy = createServer(socket => socket.destroy());
    proxy.listen(0, '127.0.0.1');
    await once(proxy, 'listening');
    browser = await chromium.launch({
      executablePath: request.browser, chromiumSandbox: true, headless: true, timeout: 6000,
      ignoreDefaultArgs: ['--disable-popup-blocking'], args: launchArgs(site, proxy.address().port),
    });
    const context = await browser.newContext({ serviceWorkers: 'block', acceptDownloads: false });
    const page = await context.newPage();
    page.setDefaultTimeout(3000);
    const cdp = await restrict(context, page, site, stop);
    reason = 'The approved development page could not be loaded. Check the URL and server.';
    await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 6000 });
    const budget = Math.floor(10000 / Math.max(1, steps.filter(step => step.action === 'inspect').length));
    for (const step of steps) {
      if (failure || !sameSite(page.url(), site)) throw new Error(restricted);
      current = { index: results.length + 1, action: step.action, passed: false };
      results.push(current);
      switch (step.action) {
        case 'inspect':
          reason = 'Could not inspect the development page.';
          Object.assign(current, await inspect(cdp, budget));
          break;
        case 'fill':
          reason = 'No unique visible editable field matched the label.';
          await fill(page, cdp, step);
          break;
        case 'click':
          reason = 'No unique clickable control matched the role and name.';
          await click(page, step, site);
          break;
        case 'expectText':
          reason = 'Expected text was not visible.';
          await expectText(page, cdp, step.text);
          break;
      }
      if (failure || !sameSite(page.url(), site)) throw new Error(restricted);
      current.passed = true;
    }
  } catch (error) {
    if (!failure) failure = [unsafe, blocked, restricted].includes(error.message) ? error.message : reason;
  } finally {
    closing = true;
    clearTimeout(timer);
    await browser?.close().catch(() => {});
    proxy?.close();
  }
  if (!failure) return { passed: true, steps: results };
  if (current) current.passed = false;
  return { passed: false, steps: results, failedStep: current?.index || 0, reason: failure };
}

process.stdout.on('error', () => {});
run().then(result => process.stdout.write(JSON.stringify(result)));

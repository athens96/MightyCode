// MC-416: what the popup does with a tab, kept apart from the popup's wiring so it can be checked without a browser
// (native/windows/web/src/browserExtension.test.ts reads this file). No network: the only way out is Native Messaging to the host
// that Mighty Code installs, which Chrome starts for this extension's ID only.
const MightyShare = (() => {
  /** The Native Messaging host Mighty Code installs (mighty-core `browser_tab::HOST_NAME`). */
  const HOST = 'dev.mightycode.browser';
  /** The most characters of visible text sent; the app keeps at most 192 KB of it. */
  const MAX_TEXT_CHARS = 200000;

  /** Only ordinary web pages are shared: never the browser's own pages, files or extension pages. */
  function shareable(url) {
    try {
      const parsed = new URL(url);
      return (parsed.protocol === 'https:' || parsed.protocol === 'http:') && parsed.hostname !== '';
    } catch {
      return false;
    }
  }

  /** The site a tab is on, as the popup shows it. */
  function site(url) {
    try {
      return new URL(url).host;
    } catch {
      return '';
    }
  }

  /** Runs inside the page (chrome.scripting.executeScript): its title, address and visible text, nothing else. Self-contained. */
  function grab(max) {
    const root = document.body || document.documentElement;
    let text = root ? root.innerText || '' : '';
    const truncated = text.length > max;
    if (truncated) {
      text = text.slice(0, max);
      const last = text.charCodeAt(text.length - 1);
      if (last >= 0xd800 && last <= 0xdbff) text = text.slice(0, -1);
    }
    return { title: document.title || '', url: location.href, text, truncated };
  }

  /** The one message the host reads. */
  function message(page) {
    return {
      type: 'share',
      title: String(page.title || '').slice(0, 1000),
      url: String(page.url || ''),
      text: String(page.text || ''),
      truncated: Boolean(page.truncated),
    };
  }

  /** What the popup says after a send: `ok` or `error`, the message's key and a detail. */
  function outcome(response, lastError) {
    if (lastError) {
      const missing = /not found|forbidden|not allowed/i.test(lastError);
      return { tone: 'error', key: missing ? 'errorNoHost' : 'errorHost', detail: lastError };
    }
    if (!response || typeof response !== 'object') return { tone: 'error', key: 'errorHost', detail: '' };
    if (response.ok === true) return { tone: 'ok', key: 'shared', detail: String(response.origin || '') };
    if (response.error === 'not_running') return { tone: 'error', key: 'errorNotRunning', detail: '' };
    if (response.error === 'refused') return { tone: 'error', key: 'errorRefused', detail: String(response.message || '') };
    return { tone: 'error', key: 'errorHost', detail: String(response.message || '') };
  }

  return { HOST, MAX_TEXT_CHARS, shareable, site, grab, message, outcome };
})();

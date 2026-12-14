// Evaluated in an isolated world. Site values are returned as data only.
(() => {
  const clip = (value, limit) => value.slice(0, limit).toWellFormed();
  const visible = (node) => node.getClientRects().length > 0 && getComputedStyle(node).visibility === 'visible';
  const auth = 'input[type="password"], input[autocomplete~="one-time-code" i], input[autocomplete~="current-password" i]';
  if (Array.from(document.querySelectorAll(auth)).some(visible)) {
    return { login: true };
  }
  const text = document.body && visible(document.body) ? document.body.innerText : '';
  const links = [];
  for (let i = 0; i < Math.min(document.links.length, 500) && links.length < 80; i++) {
    const a = document.links[i];
    if (!visible(a) || a.hasAttribute('download') || a.protocol !== 'https:' || a.href.length > 2000) continue;
    const title = (a.innerText || a.getAttribute('aria-label') || a.title || '').trim();
    if (title) links.push({ title: clip(title, 180), url: a.href });
  }
  return {
    title: clip(document.title, 300), url: clip(location.href, 8192),
    text: clip(text, 160000), truncated: text.length > 160000, links
  };
})()

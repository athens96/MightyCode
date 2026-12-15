// MC-416: the popup. The person opens it on a tab (which grants activeTab for that tab alone) and presses 이 탭 공유; nothing is read
// before that press, and nothing is read from any other tab.
const t = (key, ...subs) => chrome.i18n.getMessage(key, subs) || key;

for (const el of document.querySelectorAll('[data-i18n]')) el.textContent = t(el.dataset.i18n);

const button = document.getElementById('share');
const status = document.getElementById('status');

function say(tone, words) {
  status.hidden = false;
  status.className = `status ${tone}`;
  document.getElementById('status-text').textContent = words;
}

async function activeTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab;
}

async function show() {
  const tab = await activeTab();
  const url = tab?.url || '';
  document.getElementById('tab-title').textContent = tab?.title || t('untitled');
  document.getElementById('tab-site').textContent = MightyShare.site(url);
  if (!tab || tab.incognito || !MightyShare.shareable(url)) {
    button.disabled = true;
    say('error', t('errorNotShareable'));
  }
}

async function share() {
  button.disabled = true;
  say('busy', t('sharing'));
  const tab = await activeTab();
  if (!tab || tab.incognito || !MightyShare.shareable(tab.url || '')) {
    say('error', t('errorNotShareable'));
    return;
  }
  let page;
  try {
    const [result] = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: MightyShare.grab,
      args: [MightyShare.MAX_TEXT_CHARS],
    });
    page = result?.result;
  } catch (error) {
    say('error', t('errorNotShareable'));
    return;
  }
  if (!page || !MightyShare.shareable(page.url)) {
    say('error', t('errorNotShareable'));
    return;
  }
  chrome.runtime.sendNativeMessage(MightyShare.HOST, MightyShare.message(page), (response) => {
    const outcome = MightyShare.outcome(response, chrome.runtime.lastError?.message);
    const words = outcome.detail && outcome.key !== 'shared' ? `${t(outcome.key)} (${outcome.detail})` : t(outcome.key);
    say(outcome.tone, words);
    chrome.action.setBadgeText({ tabId: tab.id, text: outcome.tone === 'ok' ? '✓' : '!' });
    chrome.action.setBadgeBackgroundColor({ tabId: tab.id, color: outcome.tone === 'ok' ? '#1f8a4c' : '#c4342d' });
    button.disabled = outcome.tone === 'ok';
  });
}

button.addEventListener('click', () => {
  share().catch(() => say('error', t('errorHost')));
});
show().catch(() => say('error', t('errorNotShareable')));

// node --test scripts/tests/help-build.test.mjs
// Checks scripts/help/build.mjs against the real help content (--check) and against
// throwaway fixture trees. It never writes into the repository.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const BUILDER = new URL('../help/build.mjs', import.meta.url).pathname;
const NODE = process.execPath;

function run(args) {
  return spawnSync(NODE, [BUILDER, ...args], { encoding: 'utf8' });
}

function tmpDir() {
  return fs.mkdtempSync(path.join(os.tmpdir(), 'help-build-'));
}

const SHOTS = {
  version: 1,
  sections: ['getting-started', 'layout'],
  shots: [
    { id: 'welcome', section: 'getting-started', screen: 'welcome', window: { width: 1360, height: 860 } },
    { id: 'pet', section: 'layout', screen: 'companion-pet', themes: ['dark'] },
  ],
};
const LOCALE = { ko: { 'menu.openProject': '프로젝트 폴더 열기…', 'menu.settings': '설정…', 'pane.count': '{count}개' },
  en: { 'menu.openProject': 'Open Project Folder…', 'menu.settings': 'Settings…', 'pane.count': '{count} panes' } };
const SITE = { title: 'T', contents: 'C', placeholder: 'soon', note: 'Note', warning: 'Warning', tip: 'Tip' };

const PAGE_KO = {
  'getting-started.md': `---
title: 시작하기
order: 1
section: getting-started
---
첫 화면입니다.

## 폴더 열기 {#open}
1. {{ui:menu.openProject}}를 누르거나 {{kbd:⌘O}}를 누릅니다.
2. 폴더를 고릅니다.

![[welcome]]

> [!note]
> [화면 구성](layout.md#tabs)을 보세요.
`,
  'layout.md': `---
title: 화면 구성
order: 2
section: layout
---
## 탭 {#tabs}
| 키 | 동작 |
|---|---|
| {{kbd:⌘,}} | {{ui:menu.settings}} |

![[pet]]
`,
};
const PAGE_EN = {
  'getting-started.md': `---
title: Getting started
order: 1
section: getting-started
---
The first window.

## Open a folder {#open}
1. Click {{ui:menu.openProject}} or press {{kbd:⌘O}}.
2. Pick a folder.

![[welcome]]

> [!note]
> See [the layout](layout.md#tabs).
`,
  'layout.md': `---
title: Layout
order: 2
section: layout
---
## Tabs {#tabs}
| Keys | Action |
|---|---|
| {{kbd:⌘,}} | {{ui:menu.settings}} |

![[pet]]
`,
};

/** A fixture repository root: docs/help (shots.json, content/ko, content/en) and locales. */
function setup(dir, { ko = PAGE_KO, en = PAGE_EN } = {}) {
  const write = (rel, content) => {
    fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true });
    fs.writeFileSync(path.join(dir, rel), typeof content === 'string' ? content : JSON.stringify(content));
  };
  write('docs/help/shots.json', SHOTS);
  write('locales/ko.json', LOCALE.ko);
  write('locales/en.json', LOCALE.en);
  write('VERSION', '9.9.9\n');
  for (const [lang, pages] of [['ko', ko], ['en', en]]) {
    if (!pages) continue;
    write(`docs/help/content/${lang}/_site.json`, SITE);
    for (const [name, text] of Object.entries(pages)) write(`docs/help/content/${lang}/${name}`, text);
  }
}

function withFixture(options, body) {
  const dir = tmpDir();
  try {
    setup(dir, options);
    body(dir);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

test('the real help content passes --check', () => {
  const r = run(['--check']);
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /help: ok/);
});

test('a consistent fixture passes --check and writes nothing', () => {
  withFixture({}, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.equal(r.status, 0, r.stderr + r.stdout);
    assert.equal(fs.existsSync(path.join(dir, 'docs/help/site')), false);
  });
});

test('an unknown shot id fails', () => {
  withFixture({ ko: { ...PAGE_KO, 'layout.md': PAGE_KO['layout.md'].replace('![[pet]]', '![[nope]]') } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /unknown shot id "nope"/);
  });
});

test('an unknown ui key fails', () => {
  withFixture({ ko: { ...PAGE_KO, 'layout.md': PAGE_KO['layout.md'].replace('menu.settings', 'menu.missing') } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /unknown ui key "menu\.missing"/);
  });
});

test('a ui key with a placeholder fails', () => {
  withFixture({ ko: { ...PAGE_KO, 'layout.md': PAGE_KO['layout.md'].replace('menu.settings', 'pane.count') } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /pane\.count.*placeholder/);
  });
});

test('a language missing a file fails', () => {
  withFixture({ en: { 'getting-started.md': PAGE_EN['getting-started.md'] } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /files differ from ko: missing \[layout\.md\]/);
  });
});

test('a heading structure that differs from ko fails', () => {
  const changed = PAGE_EN['layout.md'].replace('## Tabs {#tabs}', '## Tabs {#tabs}\n### Extra {#extra}');
  withFixture({ en: { ...PAGE_EN, 'layout.md': changed } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /heading structure differs from ko/);
  });
});

test('different ui references in a translation fail', () => {
  const changed = PAGE_EN['layout.md'].replace('{{ui:menu.settings}}', 'Settings');
  withFixture({ en: { ...PAGE_EN, 'layout.md': changed } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /ui keys differ from ko: missing \[menu\.settings\]/);
  });
});

test('a heading without an id fails', () => {
  withFixture({ ko: { ...PAGE_KO, 'layout.md': PAGE_KO['layout.md'].replace(' {#tabs}', '') } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /heading needs an id/);
  });
});

test('broken internal links fail', () => {
  const missingHeading = PAGE_KO['getting-started.md'].replace('layout.md#tabs', 'layout.md#nowhere');
  withFixture({ ko: { ...PAGE_KO, 'getting-started.md': missingHeading } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /broken link "layout\.md#nowhere"/);
  });
  const missingPage = PAGE_KO['getting-started.md'].replace('layout.md#tabs', 'faq.md');
  withFixture({ ko: { ...PAGE_KO, 'getting-started.md': missingPage } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /broken link "faq\.md"/);
  });
});

test('a full build without shots writes pages, placeholders and the language redirect', () => {
  withFixture({}, (dir) => {
    const r = run(['--root', dir]);
    assert.equal(r.status, 0, r.stderr + r.stdout);
    const ko = fs.readFileSync(path.join(dir, 'docs/help/site/ko/index.html'), 'utf8');
    assert.match(ko, /<span class="ui" title="menu.openProject">프로젝트 폴더 열기…<\/span>/);
    assert.match(ko, /<kbd>⌘<\/kbd><kbd>O<\/kbd>/);
    assert.match(ko, /class="ph t-light"[^>]*><b>welcome<\/b>/);
    assert.match(ko, /href="#layout-tabs"/);
    assert.match(ko, /id="getting-started-open"/);
    // zh and ja have no content yet: listed, greyed out
    assert.match(ko, /<span lang="zh-Hans" aria-disabled="true"[^>]*>简体中文<\/span>/);
    assert.match(ko, /<a lang="en" hreflang="en" href="..\/en\/index.html">English<\/a>/);
    const en = fs.readFileSync(path.join(dir, 'docs/help/site/en/index.html'), 'utf8');
    assert.match(en, />Open Project Folder…</);
    const root = fs.readFileSync(path.join(dir, 'docs/help/site/index.html'), 'utf8');
    assert.match(root, /var built=\["ko","en"\],pick="en"/);
  });
});

// A 1×1 PNG: the builder encodes it (cwebp) or copies it (no cwebp).
const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');

function captureFixture(dir) {
  for (const lang of ['zh', 'ja']) fs.cpSync(path.join(dir, 'docs/help/content/en'), path.join(dir, 'docs/help/content', lang), { recursive: true });
  const shots = path.join(dir, 'artifact');
  const folder = (lang) => path.join(shots, `mighty-help-${lang}`, 'help-shots', lang);
  const site = path.join(dir, 'test site');
  const args = ['--root', dir, '--out', site];
  for (const language of ['ko', 'en', 'zh', 'ja']) {
    const manifest = { language, appVersion: '9.9.9', passed: true, shots: [] };
    fs.mkdirSync(folder(language), { recursive: true });
    for (const { id, themes = ['light', 'dark'] } of SHOTS.shots) {
      for (const theme of themes) {
        const file = `${id}-${theme}.png`;
        manifest.shots.push({ id, theme, file, status: 'ok', pixelWidth: 1, pixelHeight: 1 });
        fs.writeFileSync(path.join(folder(language), file), PNG);
      }
    }
    fs.writeFileSync(path.join(folder(language), 'manifest.json'), JSON.stringify(manifest));
  }
  return { site, folder, build: [...args, '--shots', shots], verify: [...args, '--check-site'], preview: args };
}

test('--shots checks all four captures before writing and replaces newer cached encodings', () => {
  withFixture({}, (dir) => {
    const { site, build, verify, preview } = captureFixture(dir);
    const check = run([...build, '--check']);
    assert.equal(check.status, 0, check.stderr);
    assert.equal(fs.existsSync(site), false);
    const img = path.join(site, 'en/img');
    fs.mkdirSync(path.join(img, 'thumbs'), { recursive: true });
    for (const file of ['welcome-light.webp', 'welcome-light.png', 'thumbs/welcome-light.webp']) {
      fs.writeFileSync(path.join(img, file), 'old');
      const future = new Date(Date.now() + 60_000);
      fs.utimesSync(path.join(img, file), future, future);
    }
    const result = run(build);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /12 pictures, 0 placeholders/);
    const en = fs.readFileSync(path.join(site, 'en/index.html'), 'utf8');
    assert.match(en, /src="img\/welcome-light\.(webp|png)\?v=9\.9\.9" data-full="img\/welcome-light\.(webp|png)\?v=9\.9\.9"/);
    assert.equal(en.match(/src="img\/pet-dark\./g).length, 2);
    assert.doesNotMatch(en, /class="ph |\.\.\/ko\/img/);
    const files = fs.readdirSync(img).filter((name) => name !== 'thumbs');
    assert.equal(files.length, 3);
    for (const file of files) assert.ok(fs.statSync(path.join(img, file)).size > 3);
    assert.deepEqual(fs.readdirSync(path.join(img, 'thumbs')), []);
    assert.equal(run(verify).status, 0);
    assert.equal(run(preview).status, 0);
    assert.match(fs.readFileSync(path.join(site, 'en/index.html'), 'utf8'), /class="ph t-light"/);
    assert.match(run(verify).stderr, /unverified site/);
  });
});

test('a wrong --out preserves unrelated files and blocks the build before it writes', () => {
  withFixture({}, (dir) => {
    const { site, build, verify } = captureFixture(dir);
    const custom = path.join(site, 'en/img/custom-dark.png');
    fs.mkdirSync(path.dirname(custom), { recursive: true });
    fs.writeFileSync(custom, 'mine');
    assert.match(run(build).stderr, /unexpected file.*custom-dark.png/);
    assert.equal(fs.readFileSync(custom, 'utf8'), 'mine');
    assert.equal(fs.existsSync(path.join(site, 'ko')), false);
    assert.match(run(verify).stderr, /unverified site/);
    fs.rmSync(custom);
    const index = path.join(site, 'index.html');
    fs.writeFileSync(index, 'my home page');
    assert.match(run(build).stderr, /unexpected file.*index.html/);
    assert.equal(fs.readFileSync(index, 'utf8'), 'my home page');
  });
});

test('a removed shot is cleaned up only while its bytes still match the last build', () => {
  withFixture({}, (dir) => {
    const { site, folder, build, verify } = captureFixture(dir);
    assert.equal(run(build).status, 0);
    fs.writeFileSync(path.join(dir, 'docs/help/shots.json'), JSON.stringify({ ...SHOTS, shots: [SHOTS.shots[0]] }));
    for (const code of ['ko', 'en', 'zh', 'ja']) {
      const page = path.join(dir, 'docs/help/content', code, 'layout.md');
      fs.writeFileSync(page, fs.readFileSync(page, 'utf8').replace('![[pet]]', ''));
      const file = path.join(folder(code), 'manifest.json');
      const manifest = JSON.parse(fs.readFileSync(file));
      manifest.shots.pop();
      fs.writeFileSync(file, JSON.stringify(manifest));
    }
    const images = path.join(site, 'en/img');
    const old = path.join(images, fs.readdirSync(images).find((name) => name.startsWith('pet-dark.')));
    const original = fs.readFileSync(old);
    fs.writeFileSync(old, 'mine');
    assert.match(run(build).stderr, /unexpected file.*pet-dark/);
    assert.equal(fs.readFileSync(old, 'utf8'), 'mine');
    fs.writeFileSync(old, original);
    assert.equal(run(build).status, 0);
    assert.equal(fs.existsSync(old), false);
    assert.equal(run(verify).status, 0);
  });
});

test('the build never follows a symlink out of the output folder', () => {
  withFixture({}, (dir) => {
    const { site, build, preview } = captureFixture(dir);
    const outside = path.join(dir, 'outside');
    fs.mkdirSync(outside);
    const marker = path.join(outside, '.help-build.json');
    fs.writeFileSync(marker, '{}');
    fs.symlinkSync(outside, site);
    assert.match(run(build).stderr, /symlink/);
    assert.deepEqual(fs.readdirSync(outside), ['.help-build.json']);
    fs.unlinkSync(site);
    fs.mkdirSync(site);
    fs.symlinkSync(outside, path.join(site, 'ko'));
    assert.notEqual(run(preview).status, 0);
    assert.notEqual(run(build).status, 0);
    assert.deepEqual(fs.readdirSync(outside), ['.help-build.json']);
  });
});

test('--shots refuses mixed versions and incomplete or inconsistent manifests', () => {
  withFixture({}, (dir) => {
    const { folder, build } = captureFixture(dir);
    const file = path.join(folder('ja'), 'manifest.json');
    const original = JSON.parse(fs.readFileSync(file));
    for (const [change, message] of [
      [{ appVersion: '9.9.8' }, /ja: capture appVersion 9.9.8.*VERSION 9.9.9/],
      [{ appVersion: undefined }, /appVersion \(missing\)/],
      [{ language: 'ko' }, /wrong capture language/],
      [{ passed: false }, /incomplete capture/],
      [{ shots: original.shots.slice(1) }, /missing or failed welcome-light.png/],
      [{ shots: [...original.shots, original.shots[0]] }, /duplicate screenshots/],
      [{ shots: original.shots.map((s) => ({ ...s, status: 'failed' })) }, /missing or failed/],
      [{ shots: original.shots.map((s) => ({ ...s, pixelWidth: 9 })) }, /wrong dimensions/],
    ]) {
      fs.writeFileSync(file, JSON.stringify({ ...original, ...change }));
      const result = run([...build, '--check']);
      assert.notEqual(result.status, 0);
      assert.match(result.stderr, message);
    }
    fs.rmSync(file);
    assert.match(run(build).stderr, /ja: expected one manifest.json/);
  });
});

test('a missing PNG cannot fall back to another language, another folder, or a previously verified build', () => {
  withFixture({}, (dir) => {
    const { folder, build, verify } = captureFixture(dir);
    assert.equal(run(build).status, 0);
    const file = 'welcome-light.png';
    fs.mkdirSync(path.join(dir, 'artifact/en'));
    fs.renameSync(path.join(folder('en'), file), path.join(dir, 'artifact/en', file));
    assert.match(run(build).stderr, /en: missing welcome-light.png/);
    assert.match(run(verify).stderr, /unverified site/);
    fs.writeFileSync(path.join(folder('en'), file), PNG.subarray(0, 24));
    assert.match(run(build).stderr, /en: invalid PNG/);
  });
});

test('--check-site catches stale sources, changed HTML, missing or replaced pictures, and extra outputs', () => {
  withFixture({}, (dir) => {
    const { site, build, verify } = captureFixture(dir);
    // The no-cwebp path must be publishable too.
    const result = spawnSync(NODE, [BUILDER, ...build], { env: { ...process.env, PATH: '' }, encoding: 'utf8' });
    assert.equal(result.status, 0, result.stderr);
    const picture = path.join(site, 'zh/img/welcome-dark.png');
    assert.deepEqual(fs.readFileSync(picture), PNG);
    fs.rmSync(picture);
    assert.match(run(verify).stderr, /missing.*zh\/img\/welcome-dark.png/);
    fs.writeFileSync(picture, 'old');
    assert.match(run(verify).stderr, /changed.*zh\/img\/welcome-dark.png/);
    fs.writeFileSync(picture, PNG);
    const extra = path.join(site, 'ko/img/old-light.png');
    fs.writeFileSync(extra, PNG);
    assert.match(run(verify).stderr, /unexpected.*ko\/img\/old-light.png/);
    fs.rmSync(extra);
    for (const file of [path.join(site, 'index.html'), path.join(site, 'ja/index.html'), path.join(dir, 'docs/help/content/en/layout.md'),
      path.join(dir, 'locales/en.json'), path.join(dir, 'VERSION')]) {
      const original = fs.readFileSync(file, 'utf8');
      fs.writeFileSync(file, file.endsWith('.json') ? original.replace('Settings', 'Preferences') : original + 'old');
      assert.notEqual(run(verify).status, 0, file);
      fs.writeFileSync(file, original);
    }
    assert.equal(run(verify).status, 0);
  });
});

test('a Korean particle that does not fit the app label fails', () => {
  // 설정… ends in 정 (final ㅇ): 을 fits, 를 does not.
  const wrong = PAGE_KO['layout.md'].replace('| {{ui:menu.settings}} |', '| {{ui:menu.settings}}를 엽니다 |');
  withFixture({ ko: { ...PAGE_KO, 'layout.md': wrong } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /particle "를" after "설정" .* should be "을…"/);
  });
  const right = PAGE_KO['layout.md'].replace('| {{ui:menu.settings}} |', '| {{ui:menu.settings}}을 엽니다 |');
  withFixture({ ko: { ...PAGE_KO, 'layout.md': right } }, (dir) => {
    const r = run(['--root', dir, '--check']);
    assert.equal(r.status, 0, r.stderr);
  });
});

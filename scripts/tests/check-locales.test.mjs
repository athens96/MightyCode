// node --test scripts/tests/check-locales.test.mjs
// Checks check-locales.js against fixture trees and throwaway git repositories.
// It never touches the real locales or sources.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const CHECKER = new URL('../check-locales.js', import.meta.url).pathname;
const NODE = process.execPath;

function run(args) {
  return spawnSync(NODE, [CHECKER, ...args], { encoding: 'utf8' });
}

function tmpDir() {
  return fs.mkdtempSync(path.join(os.tmpdir(), 'locale-ck-'));
}

/**
 * 픽스처 디렉터리를 만든다.
 * koJson / enJson 기본값은 빈 객체 — 키가 없으면 검사 1·2·4가 자동 통과.
 * 검사 3(사본 일치)이 통과하려면 phone 사본도 원본과 같아야 한다.
 */
// A budget roomy enough that no area can be over it; fitBudget then sets each area to its count.
const ROOMY_BUDGET = {
  areas: {
    phone: 100,
    'Windows web': 100,
    'Rust app': 100,
  },
};
const BUDGET_FILE = 'scripts/korean-literal-budget.json';

/** Sets every area of the fixture's budget to the count the checker reports, so fixtures
 *  about other checks meet the ratchet exactly (a budget above its count fails too). */
function fitBudget(dir) {
  fs.mkdirSync(path.join(dir, 'scripts'), { recursive: true });
  fs.writeFileSync(path.join(dir, BUDGET_FILE), JSON.stringify(ROOMY_BUDGET));
  const report = run(['--root', dir]).stdout;
  const areas = {};
  for (const match of report.matchAll(/^ {2}(.+?) +(\d+)개 \/ 상한/gm)) areas[match[1]] = Number(match[2]);
  fs.writeFileSync(path.join(dir, BUDGET_FILE), JSON.stringify({ areas }));
}

function setup(dir, { koJson = {}, enJson = {}, zhJson = {}, jaJson = {}, files = {}, budget = 'fit' } = {}) {
  const contents = {
    ko: JSON.stringify(koJson),
    en: JSON.stringify(enJson),
    zh: JSON.stringify(zhJson),
    ja: JSON.stringify(jaJson),
  };

  // The originals, then the phone copies (check 3), all four languages.
  fs.mkdirSync(path.join(dir, 'docs'), { recursive: true });
  for (const directory of ['locales', 'mobile/src/locales']) {
    fs.mkdirSync(path.join(dir, directory), { recursive: true });
    for (const [language, content] of Object.entries(contents)) {
      fs.writeFileSync(path.join(dir, directory, `${language}.json`), content);
    }
  }

  if (budget && budget !== 'fit') {
    fs.mkdirSync(path.join(dir, 'scripts'), { recursive: true });
    fs.writeFileSync(path.join(dir, BUDGET_FILE), JSON.stringify(budget));
  }

  for (const [rel, content] of Object.entries(files)) {
    const abs = path.join(dir, rel);
    fs.mkdirSync(path.dirname(abs), { recursive: true });
    fs.writeFileSync(abs, content);
  }
  if (budget === 'fit') fitBudget(dir);
}

// A web UI source the touched-file checks (--touched-since) look at.
const WEB_FILE = 'native/windows/web/src/my-module.ts';

/** 임시 git 저장소를 초기화하고 git 실행 함수를 반환한다 */
function gitInit(dir) {
  const g = (...args) =>
    execFileSync('git', ['-C', dir, ...args], { encoding: 'utf8' }).trim();
  g('init');
  g('config', 'user.email', 'test@example.com');
  g('config', 'user.name', 'Test');
  return g;
}

/** 모든 변경을 커밋하고 HEAD SHA를 반환한다 */
function gitCommit(g, message) {
  g('add', '.');
  g('commit', '-m', message);
  return g('rev-parse', 'HEAD');
}

// ── Check 3: a missing key called with t("key") fails ─────────────────────────
test('t("key")로 부른 없는 키가 실패한다', () => {
  const dir = tmpDir();
  try {
    setup(dir, {
      files: {
        'mobile/src/App.tsx': 't("phone.missing.key")\n',
      },
    });
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 't()로 부른 없는 키는 실패해야 한다');
    assert.match(r.stderr + r.stdout, /phone\.missing\.key/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Check 4: a touched web file with a Korean literal fails ───────────────────
test('접촉된 웹 파일에 한국어 리터럴이 있으면 실패한다', () => {
  const dir = tmpDir();
  try {
    setup(dir, { files: { [WEB_FILE]: '// clean\n' } });
    const g = gitInit(dir);
    const sha = gitCommit(g, 'baseline');

    // Korean added after the baseline (uncommitted, unstaged)
    fs.writeFileSync(path.join(dir, WEB_FILE), 'const msg = "안녕하세요";\n');

    const r = run(['--root', dir, '--touched-since', sha]);
    assert.notEqual(r.status, 0, '한국어가 있는 접촉 파일은 실패해야 한다');
    assert.match(r.stderr + r.stdout, /my-module\.ts/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Check 5: an untouched web file with Korean passes ─────────────────────────
test('접촉되지 않은 웹 파일에 한국어가 있어도 통과한다', () => {
  const dir = tmpDir();
  try {
    // A file that has had Korean since the baseline
    setup(dir, { files: { [WEB_FILE]: 'const msg = "안녕하세요";\n' } });
    const g = gitInit(dir);
    const sha = gitCommit(g, 'baseline');

    // The file is not touched after the baseline
    const r = run(['--root', dir, '--touched-since', sha]);
    assert.equal(r.status, 0, `미접촉 파일은 통과해야 한다\nstderr: ${r.stderr}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Check 5b: a baseline git does not know fails loudly instead of checking nothing ──
test('git이 모르는 기준 커밋은 아무것도 보지 않고 통과하지 않고 실패한다', () => {
  const dir = tmpDir();
  try {
    setup(dir, { files: { [WEB_FILE]: '// clean\n' } });
    const g = gitInit(dir);
    gitCommit(g, 'baseline');

    const r = run(['--root', dir, '--touched-since', '4a9dbaf333a1b00831536c23cf02f32e057a237d']);
    assert.notEqual(r.status, 0, '비교할 수 없는 기준 커밋은 실패해야 한다');
    assert.match(r.stderr + r.stdout, /--touched-since 4a9dbaf3/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Check 7: a staged, uncommitted Korean file fails too (the touched set is a union) ──
// git diff --name-only catches unstaged changes and git diff --name-only --cached staged ones.
// This proves a staged (uncommitted index) change is part of the touched set.
test('staged 미커밋 Korean 파일이 실패한다 — touched set은 커밋과 미커밋의 합집합이다', () => {
  const dir = tmpDir();
  try {
    setup(dir, { files: { [WEB_FILE]: '// clean\n' } });
    const g = gitInit(dir);
    const sha = gitCommit(g, 'baseline');

    // Korean added after the baseline, staged with git add but not committed
    fs.writeFileSync(path.join(dir, WEB_FILE), 'const msg = "안녕하세요";\n');
    execFileSync('git', ['-C', dir, 'add', WEB_FILE], { encoding: 'utf8' });

    const r = run(['--root', dir, '--touched-since', sha]);
    assert.notEqual(r.status, 0, '스테이지된 Korean 파일은 실패해야 한다');
    assert.match(r.stderr + r.stdout, /my-module\.ts/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Check 8: --root keeps the git queries inside the fixture ──────────────────
// Without --root the checker uses the git of the current directory (the real repository).
// With --root <fixture> every git -C ROOT call is bound to the fixture, so a clean
// fixture passes however dirty the real working tree is.
test('--root는 git 질의를 픽스처로 제한한다 — 실제 저장소가 더럽더라도 픽스처가 통과한다', () => {
  const dir = tmpDir();
  try {
    // The fixture has no Korean file and no missing key
    setup(dir);
    const g = gitInit(dir);
    const sha = gitCommit(g, 'baseline');

    // The real repository (process.cwd()) may be dirty or have new commits by now.
    // With --root <fixture> the checker walks only the fixture and asks
    // git -C <fixture> for the diff, so the real repository does not matter.
    const r = run(['--root', dir, '--touched-since', sha]);
    assert.equal(
      r.status,
      0,
      `깨끗한 픽스처는 실제 저장소 상태와 무관하게 통과해야 한다\nstderr: ${r.stderr}`,
    );
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── MESSAGE_OK: a missing-key message names the client, the file, the key, in Korean ──
test('MESSAGE_OK — t()로 부른 없는 키: 진단에 클라이언트명·파일경로·키·한글이 있다', () => {
  const dir = tmpDir();
  try {
    setup(dir, {
      files: {
        'mobile/src/App.tsx': 't("app.t.gone")\n',
      },
    });
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0);
    const out = r.stderr + r.stdout;
    assert.match(out, /phone/, '클라이언트명이 출력에 없다');
    assert.match(out, /mobile\/src\/App\.tsx/, '파일 경로가 출력에 없다');
    assert.match(out, /app\.t\.gone/, '누락된 키가 출력에 없다');
    assert.ok(/[가-힣]/.test(out), '한글 문자가 출력에 없다');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Check 9: a docs/i18n.md checked out with CRLF passes --check ──────────────
// The Windows runner checks the repository out with autocrlf. The report is always
// written with LF, so treating a copy that differs only in line endings as out of
// date would turn CI red for that alone.
test('CRLF로 받은 docs/i18n.md도 --check를 통과한다', () => {
  const dir = tmpDir();
  try {
    setup(dir);
    const written = run(['--root', dir]);
    assert.equal(written.status, 0, `보고서를 먼저 써야 한다\nstderr: ${written.stderr}`);

    const doc = path.join(dir, 'docs', 'i18n.md');
    const lf = fs.readFileSync(doc, 'utf8');
    assert.ok(!lf.includes('\r\n'), '생성한 보고서는 LF여야 한다');
    fs.writeFileSync(doc, lf.replace(/\n/g, '\r\n'));

    const r = run(['--root', dir, '--check']);
    assert.equal(r.status, 0, `CRLF 사본은 통과해야 한다\nstdout: ${r.stdout}\nstderr: ${r.stderr}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Translations (zh, ja): a subset of en's keys with en's placeholders ──────────
// Keys used by a client source so check 4 (unused keys) passes.
const USED = {
  'native/windows/web/src/view.ts': 't("a.one");\nt("a.two");\n',
};
const KO = { 'a.one': '하나 {n}', 'a.two': '둘' };
const EN = { 'a.one': 'One {n}', 'a.two': 'Two' };

test('a translation that misses keys passes and the missing keys are counted', () => {
  const dir = tmpDir();
  try {
    setup(dir, { koJson: KO, enJson: EN, zhJson: { 'a.one': '一 {n}' }, files: USED });
    const r = run(['--root', dir]);
    assert.equal(r.status, 0, `missing translation keys must not fail\nstderr: ${r.stderr}`);
    assert.match(r.stdout, /zh {2}번역 1개, 빠진 키 1개/);
    assert.match(r.stdout, /ja {2}번역 0개, 빠진 키 2개/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a translation key that en has not got fails', () => {
  const dir = tmpDir();
  try {
    setup(dir, { koJson: KO, enJson: EN, jaJson: { 'a.three': '三' }, files: USED });
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 'a key en has not got must fail');
    assert.match(r.stderr, /ja\.json의 a\.three/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a translation whose placeholders differ from en fails', () => {
  const dir = tmpDir();
  try {
    setup(dir, { koJson: KO, enJson: EN, zhJson: { 'a.one': '一 {count}' }, files: USED });
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 'a placeholder mismatch must fail');
    assert.match(r.stderr, /a\.one의 자리표가 다릅니다: zh \{count\} \/ en \{n\}/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a translation copy that differs from the original fails', () => {
  const dir = tmpDir();
  try {
    setup(dir, { koJson: KO, enJson: EN, files: USED });
    fs.writeFileSync(path.join(dir, 'mobile/src/locales/zh.json'), '{"a.two":"二"}');
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 'a differing zh copy must fail');
    assert.match(r.stderr, /mobile\/src\/locales\/zh\.json이 locales\/zh\.json과 다릅니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── The Korean-literal budget (scripts/korean-literal-budget.json) ──────────────
const APP = 'native/windows/web/src';
const ZERO_AREAS = {
  phone: 0,
  'Windows web': 0,
  'Rust app': 0,
};
const budgetFor = (web, extra = {}) => ({ areas: { ...ZERO_AREAS, 'Windows web': web }, ...extra });
const readBudget = (dir) => JSON.parse(fs.readFileSync(path.join(dir, BUDGET_FILE), 'utf8'));

test('an area over its budget fails', () => {
  const dir = tmpDir();
  try {
    setup(dir, { budget: budgetFor(1), files: { ...USED, [`${APP}/a.ts`]: 'const a = "하나";\nconst b = "둘";\n' }, koJson: KO, enJson: EN });
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 'two literals over a budget of one must fail');
    assert.match(r.stderr, /Windows web: 한국어 하드코딩 문구가 2개로 상한 1개를 넘습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('an area at its budget passes, and one under it fails until the budget is lowered', () => {
  const dir = tmpDir();
  try {
    setup(dir, { budget: budgetFor(1), files: { ...USED, [`${APP}/a.ts`]: 'const a = "하나";\n' }, koJson: KO, enJson: EN });
    const exact = run(['--root', dir]);
    assert.equal(exact.status, 0, `a count equal to its budget must pass\nstderr: ${exact.stderr}`);

    fs.writeFileSync(path.join(dir, BUDGET_FILE), JSON.stringify(budgetFor(3)));
    const stale = run(['--root', dir]);
    assert.notEqual(stale.status, 0, 'a budget above its count must fail');
    assert.match(stale.stderr, /Windows web: 한국어 하드코딩 문구가 1개로 상한 3개보다 적습니다\. .*--write-budget/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('--write-budget lowers an area to its count', () => {
  const dir = tmpDir();
  try {
    setup(dir, { budget: budgetFor(3), files: { ...USED, [`${APP}/a.ts`]: 'const a = "하나";\n' }, koJson: KO, enJson: EN });
    const r = run(['--root', dir, '--write-budget']);
    assert.equal(r.status, 0, `--write-budget must pass\nstderr: ${r.stderr}`);
    assert.equal(readBudget(dir).areas['Windows web'], 1);
    assert.equal(readBudget(dir).areas.phone, 0, 'every area is lowered to its own count');
    assert.equal(run(['--root', dir]).status, 0, 'the lowered budget must pass');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('--write-budget never raises an area', () => {
  const dir = tmpDir();
  try {
    setup(dir, { budget: budgetFor(0), files: { ...USED, [`${APP}/a.ts`]: 'const a = "하나";\n' }, koJson: KO, enJson: EN });
    const r = run(['--root', dir, '--write-budget']);
    assert.notEqual(r.status, 0, 'a count over the budget must still fail');
    assert.equal(readBudget(dir).areas['Windows web'], 0, 'the budget must not be raised');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a missing budget file fails', () => {
  const dir = tmpDir();
  try {
    setup(dir, { budget: null, files: USED, koJson: KO, enJson: EN });
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 'no budget must fail');
    assert.match(r.stderr, /korean-literal-budget\.json이 없습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('exempt files are not counted, and an exemption that matches nothing fails', () => {
  const dir = tmpDir();
  try {
    const exemptFiles = { [`${APP}/*Diagnostics.ts`]: 'smoke harness' };
    setup(dir, { budget: budgetFor(0, { exemptFiles }), files: { ...USED, [`${APP}/GraphDiagnostics.ts`]: 'const a = "검증";\n' }, koJson: KO, enJson: EN });
    const passed = run(['--root', dir]);
    assert.equal(passed.status, 0, `an exempt file must not count\nstderr: ${passed.stderr}`);
    assert.match(passed.stdout, /Windows web +0개 \/ 상한 +0 +\(예외 1개/);

    fs.rmSync(path.join(dir, `${APP}/GraphDiagnostics.ts`));
    const stale = run(['--root', dir]);
    assert.notEqual(stale.status, 0, 'a stale exemption must fail');
    assert.match(stale.stderr, /exemptFiles .*Diagnostics\.ts에 맞는 파일이 없습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('an exempt region is not counted only in a file the budget lists', () => {
  const dir = tmpDir();
  const source = 'const ui = t("a.one");\n// i18n-exempt-begin: smoke fixture\nconst fixture = "검증";\n// i18n-exempt-end\n';
  try {
    setup(dir, {
      budget: budgetFor(0, { exemptRegions: { [`${APP}/store.ts`]: 'smoke' } }),
      files: { ...USED, [`${APP}/store.ts`]: source },
      koJson: KO,
      enJson: EN,
    });
    const passed = run(['--root', dir]);
    assert.equal(passed.status, 0, `a listed region must not count\nstderr: ${passed.stderr}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
  const unlisted = tmpDir();
  try {
    setup(unlisted, { budget: budgetFor(5), files: { ...USED, [`${APP}/store.ts`]: source }, koJson: KO, enJson: EN });
    const r = run(['--root', unlisted]);
    assert.notEqual(r.status, 0, 'a region in an unlisted file must fail');
    assert.match(r.stderr, /store\.ts에 i18n-exempt 표시가 있지만/);
  } finally {
    fs.rmSync(unlisted, { recursive: true, force: true });
  }
});

test('an unclosed exempt region fails', () => {
  const dir = tmpDir();
  try {
    setup(dir, {
      budget: budgetFor(5, { exemptRegions: { [`${APP}/store.ts`]: 'smoke' } }),
      files: { ...USED, [`${APP}/store.ts`]: '// i18n-exempt-begin: smoke\nconst fixture = "검증";\n' },
      koJson: KO,
      enJson: EN,
    });
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 'an unclosed region must fail');
    assert.match(r.stderr, /i18n-exempt-begin이 \/\/ i18n-exempt-end로 닫히지 않습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('an allowed literal is not counted, and an allow entry that matches nothing fails', () => {
  const dir = tmpDir();
  try {
    const allow = [{ file: `${APP}/motion.ts`, literals: ['읽', '검색'], reason: 'matched against summaries' }];
    setup(dir, {
      budget: budgetFor(0, { allow }),
      files: { ...USED, [`${APP}/motion.ts`]: 'const words = ["read", "읽", "검색"];\n' },
      koJson: KO,
      enJson: EN,
    });
    const passed = run(['--root', dir]);
    assert.equal(passed.status, 0, `allowed literals must not count\nstderr: ${passed.stderr}`);
    assert.match(passed.stdout, /허용 2개/);

    fs.writeFileSync(path.join(dir, `${APP}/motion.ts`), 'const words = ["read", "읽"];\n');
    const stale = run(['--root', dir]);
    assert.notEqual(stale.status, 0, 'a stale allow entry must fail');
    assert.match(stale.stderr, /allow 항목 "검색"이 .*motion\.ts에 없습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('an allowed literal quoted in a comment above it is still the code literal that is allowed', () => {
  const dir = tmpDir();
  try {
    const allow = [{ file: `${APP}/marker.ts`, literal: '첨부: ', reason: 'saved-data marker' }];
    setup(dir, {
      budget: budgetFor(0, { allow }),
      files: { ...USED, [`${APP}/marker.ts`]: '// one "첨부: " line per attachment\nconst typed = text.startsWith("첨부: ");\n' },
      koJson: KO,
      enJson: EN,
    });
    const result = run(['--root', dir]);
    assert.equal(result.status, 0, `the code literal must be the one allowed\nstderr: ${result.stderr}`);
    assert.match(result.stdout, /허용 1개/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── The last-resort count: Hangul the literal pattern cannot see ───────────────
test('Hangul nested in an interpolation counts toward its area', () => {
  const dir = tmpDir();
  try {
    setup(dir, {
      budget: budgetFor(0),
      files: { ...USED, [`${APP}/nested.ts`]: 'const a = `${flag ? `가` : `나`}`;\n' },
      koJson: KO,
      enJson: EN,
    });
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 'nested Hangul must count');
    assert.match(r.stderr, /Windows web: 한국어 하드코딩 문구가 2개로 상한 0개를 넘습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('every exempt glob that matches a file is credited', () => {
  const dir = tmpDir();
  try {
    const exemptFiles = { [`${APP}/*Diagnostics.ts`]: 'smoke harness', [`${APP}/Graph*.ts`]: 'graph smoke' };
    setup(dir, { budget: budgetFor(0, { exemptFiles }), files: { ...USED, [`${APP}/GraphDiagnostics.ts`]: 'const a = "검증";\n' }, koJson: KO, enJson: EN });
    const r = run(['--root', dir]);
    assert.equal(r.status, 0, `both globs match, so neither is stale\nstderr: ${r.stderr}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a touched web file passes when its Korean is allowed or its file is exempt, and fails on any other literal', () => {
  const dir = tmpDir();
  try {
    const extra = {
      allow: [{ file: `${APP}/names.ts`, literal: '사용자 설정', reason: 'a saved fingerprint input' }],
      exemptFiles: { [`${APP}/other-smoke.ts`]: 'smoke fixtures' },
    };
    setup(dir, {
      budget: { areas: ZERO_AREAS, ...extra },
      files: {
        [`${APP}/names.ts`]: 'const Source = "사용자 설정";\n',
        [`${APP}/other-smoke.ts`]: 'const sample = "한글 입력";\n',
      },
    });
    const g = gitInit(dir);
    const sha = gitCommit(g, 'baseline');

    // Both files are touched after the baseline but keep only what the budget leaves out.
    fs.appendFileSync(path.join(dir, `${APP}/names.ts`), '// touched\n');
    fs.appendFileSync(path.join(dir, `${APP}/other-smoke.ts`), 'const more = "두 번째";\n');
    const passed = run(['--root', dir, '--touched-since', sha]);
    assert.equal(passed.status, 0, `allowed and exempt Korean must not fail a touched file\nstderr: ${passed.stderr}`);

    // A literal the allow entry does not name still fails the touched file (and the ratchet).
    fs.appendFileSync(path.join(dir, `${APP}/names.ts`), 'const label = "프로젝트 설정";\n');
    const failed = run(['--root', dir, '--touched-since', sha]);
    assert.notEqual(failed.status, 0, 'an unlisted literal in a touched file must fail');
    assert.match(failed.stderr, /Windows web: native\/windows\/web\/src\/names\.ts에 한국어 하드코딩 문구가 1개 남아 있습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('Hangul spelled as a Unicode escape counts like Hangul typed out, in TypeScript and Rust', () => {
  const dir = tmpDir();
  try {
    setup(dir, {
      budget: { areas: ROOMY_BUDGET.areas },
      files: {
        ...USED,
        // Counted: \uXXXX and \u{XXXX} in TypeScript, \u{XXXX} in Rust, and a run of escapes in one literal.
        [`${APP}/escaped.ts`]: 'const a = "\\uD55C\\uAE00";\nconst b = "plain \\uAC00 text";\n',
        'native/tauri/src-tauri/src/escaped.rs': 'const A: &str = "\\u{D55C}\\u{AE00}";\n',
        'mobile/src/escaped.ts': "const a = '\\uAC00';\nconst b = `\\u{AC00}`;\n",
        // Not counted: an escaped backslash before u, and escapes outside Hangul (é, a surrogate range).
        [`${APP}/plain.ts`]: 'const a = "\\\\uAC00";\nconst b = "caf\\u00e9";\nconst c = "[\\uD800-\\uDBFF]";\n',
      },
      koJson: KO,
      enJson: EN,
    });
    const report = run(['--root', dir]).stdout;
    const count = (label) => Number(report.match(new RegExp(`^ {2}${label} +(\\d+)개`, 'm'))[1]);
    assert.equal(count('Windows web'), 2, report);
    assert.equal(count('Rust app'), 1, report);
    assert.equal(count('phone'), 2, report);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('an allow entry names an escaped literal decoded, and a stale one still fails', () => {
  const dir = tmpDir();
  try {
    const marker = `${APP}/marker.ts`;
    const allow = [{ file: marker, literal: '첨부: ', reason: 'saved-data marker' }];
    setup(dir, {
      budget: { areas: ZERO_AREAS, allow },
      files: { ...USED, [marker]: 'const Marker = "\\uCCA8\\uBD80: ";\n' },
      koJson: KO,
      enJson: EN,
    });
    const passed = run(['--root', dir]);
    assert.equal(passed.status, 0, `the decoded allow entry must match the escaped literal\nstderr: ${passed.stderr}`);
    assert.match(passed.stdout, /Windows web +0개 .*허용 1개/);

    fs.writeFileSync(path.join(dir, marker), 'const Marker = "\\uCCA8: ";\n');
    const stale = run(['--root', dir]);
    assert.notEqual(stale.status, 0, 'a changed escaped literal is a new literal and leaves the allow entry stale');
    assert.match(stale.stderr, /allow 항목 "첨부: "이 .*marker\.ts에 없습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a language listed as complete in scripts/locale-languages.json must carry every key', () => {
  const dir = tmpDir();
  try {
    setup(dir, { koJson: KO, enJson: EN, zhJson: { 'a.one': '一 {n}' }, jaJson: { 'a.one': '一 {n}', 'a.two': '二' }, files: USED });
    fs.writeFileSync(path.join(dir, 'scripts/locale-languages.json'), JSON.stringify({ complete: ['ko', 'en', 'zh', 'ja'], translations: [] }));
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 'a complete language missing a key must fail');
    assert.match(r.stderr + r.stdout, /a\.two/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a complete language with other placeholders than en, or a key en has not got, fails', () => {
  const dir = tmpDir();
  try {
    setup(dir, { koJson: KO, enJson: EN, zhJson: { 'a.one': '一 {count}', 'a.two': '二' }, jaJson: { 'a.one': '一 {n}', 'a.two': '二', 'a.three': '三' }, files: USED });
    fs.writeFileSync(path.join(dir, 'scripts/locale-languages.json'), JSON.stringify({ complete: ['ko', 'en', 'zh', 'ja'], translations: [] }));
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /a\.one의 자리표가 다릅니다: zh \{count\} \/ en \{n\}/);
    assert.match(r.stderr, /ja\.json의 a\.three/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Rust locale key references: catch missing keys without false positives ────
test('Rust locale calls (locale.get, self.locale().get, l.get, get_with) fail --check on missing keys', () => {
  for (const [label, snippet, key] of [
    ['locale.get', 'let s = locale.get("no.such.key");\n', 'no.such.key'],
    ['self.locale.get', 'let s = self.locale.get("rust.missing.field");\n', 'rust.missing.field'],
    ['self.locale().get', 'let s = self.locale().get("rust.missing.method");\n', 'rust.missing.method'],
    ['l.get', 'let s = l.get("rust.missing.short");\n', 'rust.missing.short'],
    ['locale.get_with', 'let s = locale.get_with("rust.missing.with", &[("n", "1")]);\n', 'rust.missing.with'],
    ['multiline get_with', 'let s = other\n    .get_with("rust.missing.multiline", &[]);\n', 'rust.missing.multiline'],
    ['Locale::new().get', 'let s = Locale::new("en").get("rust.missing.ctor");\n', 'rust.missing.ctor'],
    ['strings::get', 'let s = strings::get("rust.missing.strings");\n', 'rust.missing.strings'],
    ['strings::get_with', 'let s = mighty_run::strings::get_with("rust.missing.stringsWith", &[]);\n', 'rust.missing.stringsWith'],
  ]) {
    const dir = tmpDir();
    try {
      setup(dir, {
        koJson: KO,
        enJson: EN,
        files: {
          ...USED,
          'native/tauri/src-tauri/src/sample.rs': snippet,
        },
      });
      // Generate docs/i18n.md first for --check (would otherwise fail on missing doc)
      const docDir = tmpDir();
      try {
        setup(docDir, { koJson: KO, enJson: EN, files: USED });
        run(['--root', docDir]);
        fs.copyFileSync(path.join(docDir, 'docs/i18n.md'), path.join(dir, 'docs/i18n.md'));
      } finally {
        fs.rmSync(docDir, { recursive: true, force: true });
      }
      const r = run(['--root', dir, '--check']);
      assert.notEqual(r.status, 0, `${label} with missing key ${key} must fail --check`);
      const out = r.stderr + r.stdout;
      assert.match(out, /Rust app/, `${label}: missing Rust app label in diagnostics`);
      assert.match(out, new RegExp(key.replaceAll('.', '\\.')), `${label}: missing key ${key} in diagnostics`);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  }
});

test('non-locale .get() calls in Rust (HashMap, JSON args, prefs) do not false-positive', () => {
  const dir = tmpDir();
  try {
    const rustSource = [
      'let a = map.get("not_a_locale_key");',
      'let b = map.get("not.a.locale.key");',
      'let c = args.get("payload.field");',
      'let d = prefs.get("appUpdate.automatic");',
      'let e = html.get("dom.node");',
      'let ok1 = locale.get("a.one");',
      'let ok2 = l.get_with("a.one", &[("n", "1")]);',
      'let ok3 = self.locale().get("a.two");',
      '',
    ].join('\n');
    setup(dir, {
      koJson: KO,
      enJson: EN,
      files: {
        'native/tauri/crates/mighty-core/src/sample.rs': rustSource,
      },
    });
    const written = run(['--root', dir]);
    assert.equal(written.status, 0, `non-locale .get() must not fail\nstderr: ${written.stderr}`);
    const checked = run(['--root', dir, '--check']);
    assert.equal(checked.status, 0, `non-locale .get() must pass --check\nstderr: ${checked.stderr}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Windows web & Rust app Korean-literal ratchet ─────────────────────────────
test('unbudgeted Korean literals in native/windows/web/src/App.tsx fail --check, while *.test.tsx is skipped', () => {
  const dir = tmpDir();
  try {
    setup(dir, {
      budget: { areas: ZERO_AREAS },
      koJson: KO,
      enJson: EN,
      files: {
        ...USED,
        'native/windows/web/src/App.tsx': 'export const App = () => <div>{t("a.one")}</div>;\n',
        'native/windows/web/src/App.test.tsx': 'const fixture = "테스트 전용 문구";\n',
      },
    });
    assert.equal(run(['--root', dir]).status, 0, 'clean App.tsx + Korean in App.test.tsx must pass and write docs/i18n.md');
    assert.equal(run(['--root', dir, '--check']).status, 0, 'clean App.tsx must pass --check');

    fs.writeFileSync(
      path.join(dir, 'native/windows/web/src/App.tsx'),
      'const label = "하드코딩";\nexport const App = () => <div>\n  직접 쓴 한글\n</div>;\n',
    );
    const failed = run(['--root', dir, '--check']);
    assert.notEqual(failed.status, 0, 'hard-coded Korean in App.tsx must fail --check');
    assert.match(failed.stderr, /Windows web: 한국어 하드코딩 문구가 2개로 상한 0개를 넘습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('unbudgeted Korean literals in native/tauri/src-tauri/src/foo.rs fail --check, while #[cfg(test)], smoke_*.rs, tests/ and examples/ do not false-positive', () => {
  const dir = tmpDir();
  try {
    const cleanProdWithTests = [
      'pub struct Counter {',
      '    pub label: &\'static str,',
      '    #[cfg(test)]',
      '    calls: usize,',
      '}',
      '/// 한글 주석과 apostrophe\'s lifetime 뒤 주석도 문구가 아니다.',
      'pub fn clean<\'a>(s: &\'a str) -> &\'a str { s }',
      '#[cfg(test)]',
      'fn test_helper() -> Result<&\'static str, String> {',
      '    Ok("헬퍼 테스트 한글")',
      '}',
      '#[cfg(test)]',
      'mod tests {',
      '    #[test]',
      '    fn sample() {',
      '        let a = "단위 테스트 한글";',
      '        let b = r#"원시 문자열 테스트"#;',
      '    }',
      '}',
      '',
    ].join('\n');

    setup(dir, {
      budget: { areas: ZERO_AREAS },
      koJson: KO,
      enJson: EN,
      files: {
        ...USED,
        'native/tauri/src-tauri/src/foo.rs': cleanProdWithTests,
        'native/tauri/src-tauri/src/smoke_sample.rs': 'pub const PROBE: &str = "스모크 픽스처";\n',
        'native/tauri/crates/mighty-core/tests/integration.rs': 'const T: &str = "통합 테스트";\n',
        'native/tauri/crates/mighty-core/examples/demo.rs': 'fn main() { println!("예제 한글"); }\n',
      },
    });
    const written = run(['--root', dir]);
    assert.equal(written.status, 0, `#[cfg(test)], smoke_*.rs, tests/ and examples/ must not false-positive\nstderr: ${written.stderr}`);
    const checked = run(['--root', dir, '--check']);
    assert.equal(checked.status, 0, `clean Rust prod code must pass --check\nstderr: ${checked.stderr}`);

    // Now add hard-coded Korean in production code (both after a #[cfg(test)] struct field and as raw / escaped strings).
    fs.writeFileSync(
      path.join(dir, 'native/tauri/src-tauri/src/foo.rs'),
      cleanProdWithTests + '\npub fn bad() -> (&\'static str, &\'static str) { ("제품 한글", r#"원시 \\u{D55C}\\u{AE00}"#) }\n',
    );
    const failed = run(['--root', dir, '--check']);
    assert.notEqual(failed.status, 0, 'unbudgeted Korean in foo.rs prod code must fail --check');
    assert.match(failed.stderr, /Rust app: 한국어 하드코딩 문구가 2개로 상한 0개를 넘습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('--touched-since catches Korean literals in Windows web and Rust app while ignoring #[cfg(test)] and smoke_*.rs', () => {
  const dir = tmpDir();
  try {
    setup(dir, {
      budget: { areas: ZERO_AREAS },
      koJson: KO,
      enJson: EN,
      files: {
        ...USED,
        'native/windows/web/src/App.tsx': 'export const App = () => null;\n',
        'native/tauri/src-tauri/src/foo.rs': 'pub fn ok() -> &\'static str { "ok" }\n',
        'native/tauri/src-tauri/src/smoke_ui.rs': '// smoke\n',
      },
    });
    const g = gitInit(dir);
    const sha = gitCommit(g, 'baseline');

    // Touch foo.rs with #[cfg(test)] Korean only, and smoke_ui.rs with Korean -> must pass.
    fs.appendFileSync(
      path.join(dir, 'native/tauri/src-tauri/src/foo.rs'),
      '#[cfg(test)]\nmod tests { const S: &str = "테스트 한글"; }\n',
    );
    fs.appendFileSync(path.join(dir, 'native/tauri/src-tauri/src/smoke_ui.rs'), 'const S: &str = "스모크 한글";\n');
    const cleanTouched = run(['--root', dir, '--touched-since', sha]);
    assert.equal(cleanTouched.status, 0, `#[cfg(test)] and smoke_*.rs must pass --touched-since\nstderr: ${cleanTouched.stderr}`);

    // Touch App.tsx and foo.rs prod code with Korean -> both must be reported by --touched-since.
    fs.writeFileSync(path.join(dir, 'native/windows/web/src/App.tsx'), 'export const msg = "웹 한글";\n');
    fs.appendFileSync(path.join(dir, 'native/tauri/src-tauri/src/foo.rs'), 'pub const BAD: &str = "러스트 한글";\n');
    const dirtyTouched = run(['--root', dir, '--touched-since', sha]);
    assert.notEqual(dirtyTouched.status, 0, 'touched web/Rust prod Korean must fail');
    assert.match(dirtyTouched.stderr, /Windows web: native\/windows\/web\/src\/App\.tsx에 한국어 하드코딩 문구가 1개 남아 있습니다/);
    assert.match(dirtyTouched.stderr, /Rust app: native\/tauri\/src-tauri\/src\/foo\.rs에 한국어 하드코딩 문구가 1개 남아 있습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a fixture budget without the Windows web and Rust app areas defaults them to 0 under --root', () => {
  const dir = tmpDir();
  try {
    setup(dir, { budget: { areas: { phone: 0 } }, koJson: KO, enJson: EN, files: USED });
    const ok = run(['--root', dir]);
    assert.equal(ok.status, 0, `a phone-only fixture budget must pass\nstderr: ${ok.stderr}`);

    fs.mkdirSync(path.join(dir, 'native/tauri/src-tauri/src'), { recursive: true });
    fs.writeFileSync(path.join(dir, 'native/tauri/src-tauri/src/foo.rs'), 'pub const S: &str = "한글";\n');
    const bad = run(['--root', dir]);
    assert.notEqual(bad.status, 0, 'defaulted 0 budget must still catch Korean in Rust app');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a budget area no client has fails', () => {
  const dir = tmpDir();
  try {
    setup(dir, { budget: { areas: { ...ZERO_AREAS, 'macOS app': 0 } }, koJson: KO, enJson: EN, files: USED });
    const r = run(['--root', dir]);
    assert.notEqual(r.status, 0, 'a removed client left in the budget must fail');
    assert.match(r.stderr, /areas에 모르는 영역 macOS app이 있습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── Keys used without a literal of their own ──────────────────────────────────
const FAMILY_KO = { 'a.one': '하나 {n}', 'a.two': '둘', 'mode.grid': '격자', 'mode.focus': '집중', 'run.blocked.piRemote': '파이', 'run.blocked.other': '기타' };
const FAMILY_EN = { 'a.one': 'One {n}', 'a.two': 'Two', 'mode.grid': 'Grid', 'mode.focus': 'Focus', 'run.blocked.piRemote': 'Pi', 'run.blocked.other': 'Other' };

test('a key family built at run time is a use of every key of its shape, and only those', () => {
  for (const [label, file, source] of [
    ['Rust format!', 'native/tauri/src-tauri/src/family.rs', 'let a = l.get(&format!("mode.{name}"));\nlet b = strings::get(&format!("run.blocked.{}Remote", p));\n'],
    ['TS template literal', `${APP}/family.ts`, 'const a = t(`mode.${name}`);\nconst b = t(`run.blocked.${p}Remote`);\n'],
  ]) {
    const dir = tmpDir();
    try {
      setup(dir, { koJson: FAMILY_KO, enJson: FAMILY_EN, files: { ...USED, [file]: source } });
      const r = run(['--root', dir]);
      assert.notEqual(r.status, 0, `${label}: run.blocked.other matches no family and must stay unused`);
      assert.match(r.stderr, /run\.blocked\.other는 어느 클라이언트 소스에서도 불리지 않습니다/);
      assert.doesNotMatch(r.stderr, /mode\.grid는|mode\.focus는|run\.blocked\.piRemote는/, `${label}: the family's keys are used`);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  }
});

test('a TS key prefix concatenated with a variable is a use of the keys under it', () => {
  const dir = tmpDir();
  try {
    const ko = { 'a.one': '하나 {n}', 'a.two': '둘', 'mode.grid': '격자', 'mode.focus': '집중' };
    const en = { 'a.one': 'One {n}', 'a.two': 'Two', 'mode.grid': 'Grid', 'mode.focus': 'Focus' };
    setup(dir, { koJson: ko, enJson: en, files: { ...USED, [`${APP}/concat.ts`]: "const label = t('mode.' + preset);\n" } });
    const r = run(['--root', dir]);
    assert.equal(r.status, 0, `'mode.' + preset uses mode.grid and mode.focus\nstderr: ${r.stderr}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// MC-591: the Mac's welcome showed `layout.welcome.bodyMac`, a key no language had, and the check read only `layout.welcome.body`.
test('a key concatenated inside a segment fails, in every client that calls t()', () => {
  const ko = { 'a.one': '하나 {n}', 'a.two': '둘', 'mode.grid': '격자', 'mode.gridMac': '맥 격자' };
  const en = { 'a.one': 'One {n}', 'a.two': 'Two', 'mode.grid': 'Grid', 'mode.gridMac': 'Mac grid' };
  // The keys are all used and all exist, so nothing but the concatenation can fail.
  const whole = "t('mode.grid'); t('mode.gridMac');\n";
  for (const [label, file] of [
    ['phone', 'mobile/src/concat.ts'], ['Windows web', 'native/windows/web/src/concat.tsx'], ['web client', 'web/src/concat.ts'],
  ]) {
    for (const call of ["t('mode.grid' + mac)", 't("mode.grid"\n  + mac, { n: 1 })', "t(narrow ? 'mode.grid' : 'mode.grid' + mac)", "t('mode' + rest)"]) {
      const dir = tmpDir();
      try {
        setup(dir, { koJson: ko, enJson: en, files: { ...USED, 'native/windows/web/src/whole.ts': whole, [file]: `const label = ${call};\n` } });
        const r = run(['--root', dir]);
        assert.notEqual(r.status, 0, `${label}: ${call} must fail`);
        assert.ok(r.stderr.includes(`${label}: ${file}에서 t('mode`), r.stderr);
        assert.match(r.stderr, /키 이름 중간에 이어 붙였습니다/);
      } finally {
        fs.rmSync(dir, { recursive: true, force: true });
      }
    }
  }
});

test('a concatenated prefix fails only when no key starts with it', () => {
  const ko = { 'a.one': '하나 {n}', 'a.two': '둘', 'mode.grid': '격자' };
  const en = { 'a.one': 'One {n}', 'a.two': 'Two', 'mode.grid': 'Grid' };
  const check = (source) => {
    const dir = tmpDir();
    try {
      setup(dir, { koJson: ko, enJson: en, files: { ...USED, 'native/windows/web/src/concat.tsx': source } });
      return run(['--root', dir]);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  };
  const missing = check("t('mode.' + preset);\nt(flag ? 'a.two' : 'gone.' + preset);\n");
  assert.notEqual(missing.status, 0, 'no key starts with gone.');
  assert.match(missing.stderr, /t\('gone\.' \+ …\)로 부르지만 gone\.으로 시작하는 키가 locales\/ko\.json에 없습니다/);
  assert.doesNotMatch(missing.stderr, /t\('mode\./);

  // Text around a call, substitutions, later parts of the key and comments are not the start of a key.
  const passing = check([
    "t('mode.' + preset);",
    "const css = 'dot' + (on ? ' on' : '') + t('a.two') + 'px' + size;",
    "t('a.one', { n: 'gone.' + count });",
    "t('mode.' + (on ? 'grid' : 'list') + 'er' + rest);",
    "// t('gone.' + preset)",
    "set('gone' + preset);",
    '',
  ].join('\n'));
  assert.equal(passing.status, 0, passing.stderr);
});

test("a Rust character literal such as '\"' does not hide the keys after it", () => {
  const dir = tmpDir();
  try {
    const source = 'fn quote(s: &str) -> String { s.replace([\'"\', \'\\\\\'], "") }\nconst KEYS: [&str; 2] = ["a.one", "a.two"];\n';
    setup(dir, { koJson: KO, enJson: EN, files: { 'native/tauri/crates/mighty-core/src/keys.rs': source } });
    const r = run(['--root', dir]);
    assert.equal(r.status, 0, `the table after the character literal uses both keys\nstderr: ${r.stderr}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a help page {{ui:key}} is a use, and one naming a key the root files lack fails', () => {
  const dir = tmpDir();
  try {
    setup(dir, {
      koJson: KO,
      enJson: EN,
      files: {
        'native/windows/web/src/view.ts': 't("a.one");\n',
        'docs/help/content/en/page.md': "# Page\n\nPress {{ui:a.two}} (it's the second button).\n",
      },
    });
    const passed = run(['--root', dir]);
    assert.equal(passed.status, 0, `a.two is used by the help page\nstderr: ${passed.stderr}`);

    fs.appendFileSync(path.join(dir, 'docs/help/content/en/page.md'), 'Then {{ui:a.gone}}.\n');
    const failed = run(['--root', dir]);
    assert.notEqual(failed.status, 0, 'a help key the root files lack must fail');
    assert.match(failed.stderr, /help: docs\/help\/content\/en\/page\.md에서 부르는 a\.gone가 locales\/ko\.json에 없습니다/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

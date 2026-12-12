// node --test scripts/tests/perf-budget.test.mjs
// Checks perf-budget.mjs (MC-304) on made-up perf-result.json files in a throwaway folder.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { compare, longTasksOf, makeBaseline, METRICS, median, report, summarize } from '../perf-budget.mjs';

const SCRIPT = new URL('../perf-budget.mjs', import.meta.url).pathname;

/** A perf-result.json with every metric the budget reads; `over` replaces values by metric id. */
function result(over = {}) {
  const phase = (name, round) => {
    const id = (rest) => `${round}${name}.${rest}`;
    const pick = (rest, fallback) => (id(rest) in over ? over[id(rest)] : fallback);
    return {
      opMedian: pick('opMedian', 100),
      opP95: pick('opP95', 200),
      host: { cpuPercent: pick('hostCpu', 0.5) },
      web: { cpuPercent: pick('webCpu', 0.5) },
      memory: { webRssMB: pick('webRss', 200), hostRssMB: pick('hostRss', 100) },
      stall: { lateBeyond33SumMs: pick('stall', 1000) },
      pushVolume: { bytesPerSecond: pick('push', 50000) },
      pageLongTasks: { over100: pick('longTasks', 0) },
    };
  };
  const round = (prefix) =>
    Object.fromEntries(['idle', 'switchTabsMighty', 'addPane', 'streamMighty', 'sendBlockMighty'].map((name) => [name, phase(name, prefix)]));
  return { completed: true, phases: round(''), bigState: { phases: round('bigState.') } };
}

function tmp() {
  return fs.mkdtempSync(path.join(os.tmpdir(), 'perf-budget-'));
}

function writeRuns(dir, runs, image) {
  runs.forEach((run, index) => {
    const folder = path.join(dir, `run-${index + 1}`);
    fs.mkdirSync(folder, { recursive: true });
    fs.writeFileSync(path.join(folder, 'perf-result.json'), JSON.stringify(run));
  });
  if (image) fs.writeFileSync(path.join(dir, 'runner-image.txt'), `${image}\n`);
}

test('median of odd and even counts', () => {
  assert.equal(median([3, 1, 2]), 2);
  assert.equal(median([4, 1, 2, 3]), 2.5);
  assert.equal(median([]), null);
});

test('summarize keeps the median and range of every metric', () => {
  const summary = summarize([result({ 'addPane.opMedian': 80 }), result({ 'addPane.opMedian': 90 }), result({ 'addPane.opMedian': 120 })]);
  assert.deepEqual(summary.metrics['addPane.opMedian'], { median: 90, min: 80, max: 120 });
  assert.equal(Object.keys(summary.metrics).length, METRICS.length);
});

test('a metric worse by more than the budget and the floor is worse; within either is the same', () => {
  const base = summarize([result()]);
  const worse = compare(base, summarize([result({ 'addPane.opMedian': 130 })]));
  assert.equal(worse.rows.find((r) => r.metric.id === 'addPane.opMedian').verdict, 'worse');
  // +20 % exactly is within budget.
  const edge = compare(base, summarize([result({ 'addPane.opMedian': 120 })]));
  assert.equal(edge.rows.find((r) => r.metric.id === 'addPane.opMedian').verdict, 'same');
  // +60 % of a small number, but under the 10 ms floor.
  const small = compare(summarize([result({ 'streamMighty.opMedian': 5 })]), summarize([result({ 'streamMighty.opMedian': 8 })]));
  assert.equal(small.rows.find((r) => r.metric.id === 'streamMighty.opMedian').verdict, 'same');
  // CPU: 0.05 % -> 0.7 % is under the 1 point floor.
  const cpu = compare(summarize([result({ 'idle.hostCpu': 0.05 })]), summarize([result({ 'idle.hostCpu': 0.7 })]));
  assert.equal(cpu.rows.find((r) => r.metric.id === 'idle.hostCpu').verdict, 'same');
});

test('better is reported the other way, and send p95 has its own wider budget', () => {
  const base = summarize([result()]);
  const better = compare(base, summarize([result({ 'bigState.idle.webRss': 150 })]));
  assert.equal(better.rows.find((r) => r.metric.id === 'bigState.idle.webRss').verdict, 'better');
  const send = compare(base, summarize([result({ 'sendBlockMighty.opP95': 260 })]));
  assert.equal(send.rows.find((r) => r.metric.id === 'sendBlockMighty.opP95').verdict, 'same');
  const sendWorse = compare(base, summarize([result({ 'sendBlockMighty.opP95': 280 })]));
  assert.equal(sendWorse.rows.find((r) => r.metric.id === 'sendBlockMighty.opP95').verdict, 'worse');
});

test('long tasks over 100 ms are counted across both rounds and any increase warns', () => {
  const run = result({ 'addPane.longTasks': 1, 'bigState.streamMighty.longTasks': 2 });
  assert.equal(longTasksOf(run), 3);
  const comparison = compare(summarize([result()]), summarize([run]));
  assert.equal(comparison.longTasksWorse, true);
});

test('the report lists worse rows, the image note and a missing side', () => {
  const baseline = makeBaseline({ results: [result()], image: 'macos-26 20261130 ARM64' }, { os: 'macos', commit: 'abc1234' });
  const current = { image: 'macos-26 20261207 ARM64', runs: 1, ...summarize([result({ 'addPane.opMedian': 200 })]) };
  const markdown = report([
    { os: 'macos', baseline, current, comparison: compare(baseline, current) },
    { os: 'windows', missing: '기준선 파일이 없습니다.' },
  ]);
  assert.match(markdown, /^<!-- perf-budget -->/);
  assert.match(markdown, /\| 창 추가 중앙값 \| 100 ms \| 200 ms \| \+100% \|/);
  assert.match(markdown, /러너 이미지가 기준선과 다릅니다/);
  assert.match(markdown, /### windows\n\n기준선 파일이 없습니다\./);
});

test('the CLI writes a baseline, then compares and only warns (exit 0)', () => {
  const dir = tmp();
  const before = path.join(dir, 'before', 'perf-result-windows');
  writeRuns(before, [result(), result({ 'addPane.opMedian': 110 }), result({ 'addPane.opMedian': 90 })], 'win25 20261207.335.1 X64');
  const baselines = path.join(dir, 'baselines');
  const made = spawnSync(process.execPath, [SCRIPT, 'baseline', before, '--os', 'windows', '--commit', 'abc1234', '--run', '42', '--out', path.join(baselines, 'baseline-windows.json')], { encoding: 'utf8' });
  assert.equal(made.status, 0, made.stderr);
  const saved = JSON.parse(fs.readFileSync(path.join(baselines, 'baseline-windows.json'), 'utf8'));
  assert.equal(saved.runs, 3);
  assert.equal(saved.image, 'win25 20261207.335.1 X64');
  assert.equal(saved.metrics['addPane.opMedian'].median, 100);

  const after = path.join(dir, 'after');
  writeRuns(path.join(after, 'perf-result-windows'), [result({ 'addPane.opMedian': 150 })], 'win25 20261207.335.1 X64');
  const out = path.join(dir, 'report.md');
  const compared = spawnSync(process.execPath, [SCRIPT, 'compare', after, '--baseline', baselines, '--out', out], { encoding: 'utf8' });
  assert.equal(compared.status, 0, compared.stderr);
  assert.match(compared.stdout, /::warning title=Perf budget \(windows\)::addPane\.opMedian 100 -> 150 ms \(\+50%\)/);
  const markdown = fs.readFileSync(out, 'utf8');
  assert.match(markdown, /### macos\n\n기준선 파일/);
  assert.doesNotMatch(markdown, /러너 이미지가 기준선과 다릅니다/);
});

test('a partial perf-result.json is skipped, and no results is reported, not thrown', () => {
  const dir = tmp();
  const results = path.join(dir, 'perf-result-macos', 'run-1');
  fs.mkdirSync(results, { recursive: true });
  fs.writeFileSync(path.join(results, 'perf-result.json'), '{"completed": fal');
  const baselines = path.join(dir, 'b');
  fs.mkdirSync(baselines);
  fs.writeFileSync(path.join(baselines, 'baseline-macos.json'), JSON.stringify(makeBaseline({ results: [result()], image: null }, { os: 'macos' })));
  const out = path.join(dir, 'r.md');
  const compared = spawnSync(process.execPath, [SCRIPT, 'compare', dir, '--baseline', baselines, '--out', out], { encoding: 'utf8' });
  assert.equal(compared.status, 0, compared.stderr);
  assert.match(fs.readFileSync(out, 'utf8'), /이번 실행에 결과\(perf-result\.json\)가 없습니다/);
});

function recheckFixture(t, initial, os = 'windows') {
  const dir = tmp();
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const before = path.join(dir, `perf-result-${os}`);
  const retry = path.join(dir, `perf-recheck-${os}`);
  writeRuns(before, Array(5).fill(initial), 'current');
  const baseline = makeBaseline({ results: [result()], image: 'old' }, { os });
  fs.writeFileSync(path.join(dir, `baseline-${os}.json`), JSON.stringify(baseline));
  function cli(...args) {
    const run = spawnSync(process.execPath, [SCRIPT, ...args, '--baseline', dir, '--runs', '5'], { encoding: 'utf8' });
    assert.equal(run.status, 0, run.stderr);
    return run.stdout.trim();
  }
  return {
    decision: () => cli('recheck', before, '--os', os),
    report: () => cli('compare', dir, '--recheck', '5'),
    repeat: (sample, count = 5, image = 'current') => writeRuns(retry, Array(count).fill(sample), image),
  };
}

test('only an OS over budget requests a retry, including long tasks alone', t => {
  assert.equal(recheckFixture(t, result(), 'macos').decision(), 'false');
  const fixture = recheckFixture(t, result({ 'idle.longTasks': 1 }));
  assert.equal(fixture.decision(), 'true');
  fixture.repeat(result());
  assert.match(fixture.report(), /100 ms 넘는 페이지 long task \| 0 \| 1 \| 0 \| 재현 안 됨/);
});

test('independent samples distinguish repeated, transient and new warnings', t => {
  const fixture = recheckFixture(t, result({ 'addPane.opMedian': 150, 'idle.hostCpu': 5 }));
  assert.equal(fixture.decision(), 'true');
  fixture.repeat(result({ 'addPane.opMedian': 140, 'idle.webCpu': 4 }));
  const text = fixture.report();
  assert.match(text, /창 추가 중앙값 \| 100 ms \| 150 ms \| 140 ms \| 재현 \|/);
  assert.match(text, /::notice .*idle.hostCpu .*재현 안 됨/);
  assert.match(text, /::warning .*idle.webCpu .*재측정에서만 초과/);
  assert.match(text, /러너 이미지가 기준선과 다릅니다/);
});

test('incomplete initial results cannot pass or trigger remeasurement', t => {
  const fixture = recheckFixture(t, { ...result({ 'addPane.opMedian': 150 }), completed: false });
  assert.equal(fixture.decision(), 'false');
  assert.match(fixture.report(), /판정 보류/);
  assert.doesNotMatch(fixture.report(), /예산을 넘은 지표가 없습니다/);
});

test('missing, partial, incomplete or different-image retries keep the original warning', t => {
  const fixture = recheckFixture(t, result({ 'addPane.opMedian': 150 }));
  function pending() {
    const text = fixture.report();
    assert.match(text, /재측정 미완료/);
    assert.match(text, /::warning .*addPane.opMedian/);
    assert.doesNotMatch(text, /재현 안 됨/);
  }
  pending();
  fixture.repeat(result(), 4);
  pending();
  fixture.repeat(result({ 'addPane.opMedian': null }));
  pending();
  fixture.repeat(result(), 5, 'other');
  pending();
});

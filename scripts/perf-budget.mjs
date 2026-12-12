#!/usr/bin/env node
// MC-304: the perf budget. Compares a perf.yml run's results (perf-result.json under perf-result-<os>/) with the baseline kept in the
// repository (perf/baseline-<os>.json) and reports every metric that got worse by more than its budget. It only warns: it never fails
// the job, because GitHub's hosted runners move (MC-314: a new image under the same label changed the Mac's add-pane time by ~90 ms).
//
//   node scripts/perf-budget.mjs baseline <results dir> --os <macos|windows> --commit <sha> --run <id> [--out perf/baseline-<os>.json]
//       Writes a baseline from every perf-result.json under <results dir> (the median of the runs, with their range).
//   node scripts/perf-budget.mjs recheck <initial dir> --os <macos|windows> --runs N
//       Prints only true or false for the matrix job.
//   node scripts/perf-budget.mjs compare <results dir> [--runs N --recheck N] [--baseline perf] [--out <file.md>]
//       <results dir> holds perf-result-macos/ and perf-result-windows/ (perf.yml's artifacts). Prints a Markdown report, writes it to
//       --out, and prints a GitHub `::warning` line for each metric over budget.
//
// Update a baseline only when a merged change meant to move a number (docs/performance.md).

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/**
 * Higher is worse for every metric. `floor` is the least absolute change that counts, so a 5 ms stream op going to 8 ms is not +60 %;
 * `budget` overrides BUDGET for a metric that moves more between identical runs. The CPU floors are 1 point: the first idle phase, right
 * after start, read 0.05 % and 0.7 % on Windows for the same code.
 */
export const METRICS = [
  ...['', 'bigState.'].flatMap((round) => [
    ...['switchTabsMighty', 'addPane', 'streamMighty', 'sendBlockMighty'].flatMap((phase) => [
      { id: `${round}${phase}.opMedian`, round, phase, path: ['opMedian'], unit: 'ms', floor: 10 },
      // MC-304: send->drawn's p95 moved by up to 24 % between same-code, same-image runs on the Mac (3 runs each).
      { id: `${round}${phase}.opP95`, round, phase, path: ['opP95'], unit: 'ms', floor: 15, ...(phase === 'sendBlockMighty' ? { budget: 0.35 } : {}) },
    ]),
    { id: `${round}idle.hostCpu`, round, phase: 'idle', path: ['host', 'cpuPercent'], unit: '%', floor: 1 },
    { id: `${round}idle.webCpu`, round, phase: 'idle', path: ['web', 'cpuPercent'], unit: '%', floor: 1 },
    { id: `${round}idle.webRss`, round, phase: 'idle', path: ['memory', 'webRssMB'], unit: 'MB', floor: 15 },
    { id: `${round}idle.hostRss`, round, phase: 'idle', path: ['memory', 'hostRssMB'], unit: 'MB', floor: 15 },
    { id: `${round}streamMighty.stall`, round, phase: 'streamMighty', path: ['stall', 'lateBeyond33SumMs'], unit: 'ms', floor: 500 },
    { id: `${round}streamMighty.push`, round, phase: 'streamMighty', path: ['pushVolume', 'bytesPerSecond'], unit: 'B/s', floor: 10240 },
  ]),
];

/** Worse by more than this share of the baseline (and by more than the metric's floor) is over budget. */
export const BUDGET = 0.2;

const PHASES = ['idle', 'switchTabsMighty', 'addPane', 'streamMighty', 'sendBlockMighty'];

function phaseOf(result, round, phase) {
  const phases = round ? result?.bigState?.phases : result?.phases;
  return phases?.[phase];
}

export function valueOf(result, metric) {
  let value = phaseOf(result, metric.round, metric.phase);
  for (const key of metric.path) value = value?.[key];
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

/** Page long tasks over 100 ms across every phase of both rounds (the target is 0; WebKit does not report them). */
export function longTasksOf(result) {
  let total = 0;
  for (const round of ['', 'bigState.']) {
    for (const phase of PHASES) total += phaseOf(result, round, phase)?.pageLongTasks?.over100 ?? 0;
  }
  return total;
}

export function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  if (!sorted.length) return null;
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

const round1 = (value) => Math.round(value * 100) / 100;

/** The results of one OS: every perf-result.json under `dir`, and the runner image perf.yml wrote beside them. */
export function readResults(dir) {
  const results = [];
  let image = null;
  const walk = (folder) => {
    for (const entry of fs.readdirSync(folder, { withFileTypes: true })) {
      const full = path.join(folder, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.name === 'perf-result.json') {
        try {
          results.push(JSON.parse(fs.readFileSync(full, 'utf8')));
        } catch {
          // A run cut short leaves a partial file: it is not a result.
        }
      } else if (entry.name === 'runner-image.txt') image = fs.readFileSync(full, 'utf8').trim() || null;
    }
  };
  if (fs.existsSync(dir)) walk(dir);
  return { results: results.filter((r) => r && r.phases), image };
}

/** Each metric's median over the runs, with the runs' range. */
export function summarize(results) {
  const metrics = {};
  for (const metric of METRICS) {
    const values = results.map((r) => valueOf(r, metric)).filter((v) => v !== null);
    if (!values.length) continue;
    metrics[metric.id] = { median: round1(median(values)), min: round1(Math.min(...values)), max: round1(Math.max(...values)) };
  }
  return { metrics, longTasksOver100: Math.max(0, ...results.map(longTasksOf)) };
}

export function makeBaseline({ results, image }, { os, commit = null, run = null, date = new Date().toISOString().slice(0, 10) }) {
  return { os, image, commit, run, date, runs: results.length, budget: BUDGET, ...summarize(results) };
}

/**
 * One row per metric present on both sides. `worse` when the current median is over the baseline by more than BUDGET and by more than
 * the metric's floor; `better` for the same margin the other way.
 */
export function compare(baseline, current) {
  const rows = [];
  for (const metric of METRICS) {
    const base = baseline.metrics?.[metric.id]?.median;
    const now = current.metrics?.[metric.id]?.median;
    if (typeof base !== 'number' || typeof now !== 'number') continue;
    const delta = now - base;
    const ratio = base > 0 ? delta / base : delta > 0 ? Infinity : 0;
    const over = Math.abs(delta) > metric.floor && Math.abs(ratio) > (metric.budget ?? BUDGET);
    rows.push({ metric, base, now, delta, ratio, verdict: over ? (delta > 0 ? 'worse' : 'better') : 'same' });
  }
  const longTasks = { base: baseline.longTasksOver100 ?? 0, now: current.longTasksOver100 ?? 0 };
  return { rows, longTasks, longTasksWorse: longTasks.now > longTasks.base };
}

const LABELS = {
  switchTabsMighty: '탭 전환',
  addPane: '창 추가',
  streamMighty: '스트리밍',
  sendBlockMighty: '보내기→그려짐',
  idle: '유휴',
};

export function labelOf(metric) {
  const round = metric.round ? '큰 상태 ' : '';
  const what = {
    opMedian: '중앙값',
    opP95: 'p95',
    'host.cpuPercent': '호스트 CPU',
    'web.cpuPercent': '웹 CPU',
    'memory.webRssMB': '웹 RSS',
    'memory.hostRssMB': '호스트 RSS',
    'stall.lateBeyond33SumMs': 'UI 스레드 지연 합',
    'pushVolume.bytesPerSecond': 'push 양',
  }[metric.path.join('.')];
  return `${round}${LABELS[metric.phase]} ${what}`;
}

function format(value, unit) {
  if (unit === 'B/s') return `${round1(value / 1024)} KB/s`;
  return `${round1(value)} ${unit}`;
}

function percent(ratio) {
  if (!Number.isFinite(ratio)) return '새로 생김';
  return `${ratio > 0 ? '+' : ''}${Math.round(ratio * 100)}%`;
}

function overBudget(comparison) {
  return comparison.longTasksWorse || comparison.rows.some(row => row.verdict === 'worse');
}

function measure(dir, os, baseline, expected) {
  const { results, image } = readResults(dir);
  if (!results.length) return { missing: '이번 실행에 결과(perf-result.json)가 없습니다. 잡이 취소되었거나 시간 초과일 수 있습니다.' };
  if (expected !== undefined) {
    const complete = results.filter(r => r.completed === true &&
      METRICS.every(m => !baseline.metrics[m.id] || valueOf(r, m) !== null) &&
      (os !== 'windows' || ['', 'bigState.'].every(round =>
        PHASES.every(phase => Number.isFinite(phaseOf(r, round, phase)?.pageLongTasks?.over100)))));
    if (results.length !== Number(expected) || complete.length !== results.length) {
      return { missing: `예정 ${expected}회 중 유효한 결과가 ${complete.length}회입니다. 판정 보류.` };
    }
  }
  const current = { image, runs: results.length, ...summarize(results) };
  return { current, comparison: compare(baseline, current) };
}

// Keep the two samples independent. A new warning in the second sample never triggers a third.
function recheckRows(first, second) {
  const rows = [];
  function add(id, label, base, initial, retry, firstOver, secondOver) {
    if (!firstOver && !secondOver) return;
    const status = firstOver ? (secondOver ? '재현' : '재현 안 됨') : '재측정에서만 초과';
    rows.push({ id, label, base, initial, retry, status, warning: secondOver });
  }
  for (const { metric, base, now, verdict } of first.rows) {
    const next = second.rows.find(row => row.metric.id === metric.id);
    const fmt = value => format(value, metric.unit);
    add(metric.id, labelOf(metric), fmt(base), fmt(now), fmt(next.now), verdict === 'worse', next.verdict === 'worse');
  }
  add('longTasksOver100', '100 ms 넘는 페이지 long task', first.longTasks.base, first.longTasks.now,
    second.longTasks.now, first.longTasksWorse, second.longTasksWorse);
  return rows;
}

export const MARKER = '<!-- perf-budget -->';

/** The Markdown report: one section per OS, the over-budget rows first, every row under a fold. */
export function report(sections) {
  const lines = [MARKER, '## 성능 예산 (MC-304)', ''];
  lines.push(`기준선보다 ${Math.round(BUDGET * 100)}% 넘게, 그리고 지표별 최소 폭보다 크게 나빠진 지표를 알립니다. 경고만 하고 막지 않습니다.`);
  lines.push('');
  for (const section of sections) {
    lines.push(`### ${section.os}`);
    if (section.missing) {
      lines.push('', section.missing, '');
      continue;
    }
    const { baseline, current, comparison } = section;

    lines.push('');
    lines.push(`- 기준선: \`${baseline.commit ?? '?'}\`, ${baseline.runs}회, 이미지 \`${baseline.image ?? '알 수 없음'}\``);
    lines.push(`- 이번: ${current.runs}회, 이미지 \`${current.image ?? '알 수 없음'}\``);
    if (!baseline.image || !current.image) lines.push('- ⚠️ 러너 이미지를 알 수 없어 같은 이미지인지 확인하지 못했습니다.');
    else if (baseline.image !== current.image) lines.push('- ⚠️ 러너 이미지가 기준선과 다릅니다. 차이는 이미지 탓일 수 있으니 참고만 하세요(docs/performance.md).');
    const worse = comparison.rows.filter((row) => row.verdict === 'worse');
    const better = comparison.rows.filter((row) => row.verdict === 'better');
    lines.push('');
    if (section.retry?.missing) lines.push(`⚠️ 재측정 미완료 · 판정 보류. ${section.retry.missing}`, '');
    if (section.rows) {
      lines.push(`같은 러너에서 ${section.retry.current.runs}회 재측정했습니다.`, '',
        '| 지표 | 기준선 | 최초 | 재측정 | 결과 |', '|---|---:|---:|---:|---|');
      for (const row of section.rows) {
        lines.push(`| ${row.label} | ${row.base} | ${row.initial} | ${row.retry} | ${row.status} |`);
      }
      lines.push('', '아래 개선 목록과 전체 지표는 최초 측정 기준입니다.');
    } else if (!worse.length && !comparison.longTasksWorse) lines.push('예산을 넘은 지표가 없습니다.');
    else {
      lines.push('| 나빠진 지표 | 기준선 | 이번 | 변화 |', '|---|---:|---:|---:|');
      for (const row of worse) {
        lines.push(`| ${labelOf(row.metric)} | ${format(row.base, row.metric.unit)} | ${format(row.now, row.metric.unit)} | ${percent(row.ratio)} |`);
      }
      if (comparison.longTasksWorse) {
        lines.push(`| 100 ms 넘는 페이지 long task | ${comparison.longTasks.base} | ${comparison.longTasks.now} | 늘어남 |`);
      }
    }
    if (better.length) lines.push('', `좋아진 지표: ${better.map((row) => `${labelOf(row.metric)} ${percent(row.ratio)}`).join(', ')}`);
    lines.push('', '<details><summary>모든 지표</summary>', '', '| 지표 | 기준선 (범위) | 이번 (범위) | 변화 |', '|---|---:|---:|---:|');
    for (const row of comparison.rows) {
      const range = (side) => {
        const m = side.metrics[row.metric.id];
        return `${format(m.median, row.metric.unit)} (${format(m.min, row.metric.unit)}–${format(m.max, row.metric.unit)})`;
      };
      const mark = row.verdict === 'worse' ? ' ⚠️' : row.verdict === 'better' ? ' ✅' : '';
      lines.push(`| ${labelOf(row.metric)} | ${range(baseline)} | ${range(current)} | ${percent(row.ratio)}${mark} |`);
    }
    lines.push('', '</details>', '');
  }
  return `${lines.join('\n')}\n`;
}

function options(argv) {
  const positional = [];
  const named = {};
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i].startsWith('--')) named[argv[i].slice(2)] = argv[++i];
    else positional.push(argv[i]);
  }
  return { positional, named };
}

function main(argv) {
  const [command, ...rest] = argv;
  const { positional, named } = options(rest);
  if (command === 'baseline') {
    const [dir] = positional;
    if (!dir || !named.os) throw new Error('usage: perf-budget.mjs baseline <results dir> --os <macos|windows> [--commit <sha>] [--run <id>] [--out <file>]');
    const read = readResults(dir);
    if (!read.results.length) throw new Error(`no perf-result.json under ${dir}`);
    const baseline = makeBaseline(read, { os: named.os, commit: named.commit ?? null, run: named.run ?? null });
    const out = named.out ?? path.join('perf', `baseline-${named.os}.json`);
    fs.mkdirSync(path.dirname(out), { recursive: true });
    fs.writeFileSync(out, `${JSON.stringify(baseline, null, 2)}\n`);
    console.log(`${out}: ${baseline.runs} runs, image ${baseline.image ?? 'unknown'}`);
    return 0;
  }
  const baselineDir = named.baseline ?? 'perf';
  if (command === 'recheck') {
    const [dir] = positional;
    if (!dir || !['windows', 'macos'].includes(named.os) || !named.runs) throw new Error('recheck needs dir, --os and --runs');
    const file = path.join(baselineDir, `baseline-${named.os}.json`);
    const sample = fs.existsSync(file) && measure(dir, named.os, JSON.parse(fs.readFileSync(file, 'utf8')), named.runs);
    console.log(Boolean(sample.comparison && overBudget(sample.comparison)));
    return 0;
  }
  if (command === 'compare') {
    const [dir] = positional;
    if (!dir) throw new Error('usage: perf-budget.mjs compare <results dir> [--baseline <dir>] [--out <file.md>]');
    const sections = [];
    for (const os of ['macos', 'windows']) {
      const baselineFile = path.join(baselineDir, `baseline-${os}.json`);
      if (!fs.existsSync(baselineFile)) {
        sections.push({ os, missing: `기준선 파일(\`${baselineFile}\`)이 없어 비교하지 않았습니다.` });
        continue;
      }
      const baseline = JSON.parse(fs.readFileSync(baselineFile, 'utf8'));
      const section = { os, baseline, ...measure(path.join(dir, `perf-result-${os}`), os, baseline, named.runs) };
      sections.push(section);
      if (section.missing) continue;
      const { current, comparison } = section;
      if (named.recheck && overBudget(comparison)) {
        const retry = measure(path.join(dir, `perf-recheck-${os}`), os, baseline, named.recheck);
        if (!retry.missing && (!current.image || current.image !== retry.current.image)) {
          retry.missing = '최초 측정과 동일한 러너 이미지를 확인하지 못했습니다.';
        }
        section.retry = retry;
        if (!retry.missing) {
          section.rows = recheckRows(comparison, retry.comparison);
          for (const row of section.rows) {
            console.log(`::${row.warning ? 'warning' : 'notice'} title=Perf budget (${os})::${row.id} ${row.initial} -> ${row.retry} (${row.status})`);
          }
          continue;
        }
      }
      for (const row of comparison.rows.filter((r) => r.verdict === 'worse')) {
        console.log(`::warning title=Perf budget (${os})::${row.metric.id} ${round1(row.base)} -> ${round1(row.now)} ${row.metric.unit} (${percent(row.ratio)})`);
      }
      if (comparison.longTasksWorse) console.log(`::warning title=Perf budget (${os})::page long tasks over 100 ms: ${comparison.longTasks.base} -> ${comparison.longTasks.now}`);
    }
    const markdown = report(sections);
    if (named.out) fs.writeFileSync(named.out, markdown);
    else process.stdout.write(markdown);
    return 0;
  }
  throw new Error('usage: perf-budget.mjs <baseline|recheck|compare> ...');
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 2;
  }
}

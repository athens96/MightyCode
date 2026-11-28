#!/usr/bin/env node
// Usage: node scripts/check-design-tokens.js                  # check the two ratchets against their budgets
//        node scripts/check-design-tokens.js --check          # the same
//        node scripts/check-design-tokens.js --write          # lower every budget to today's counts
//        node scripts/check-design-tokens.js --write-budget   # the same (the check-locales.js spelling)
//        node scripts/check-design-tokens.js --root <dir>     # check another root (fixture tests)
//
// Two ratchets that may only go down, and one shape check. Plain node only, no dependencies.
//
// 1. Spacing literals (scripts/spacing-literal-budget.json), from the dense spacing work: every
//    gap is meant to come from the spacing scale and every named inset from the contract
//    (native/contracts/fixtures/design-tokens.json metrics.spacing / inset / layout, read by
//    the phone theme). This counts the raw numbers still written where a spacing goes, per area.
//    A number counts when its value is 2 or more (0 and 1 stay allowed: resets and hairlines); a
//    negative number counts by its size.
//
//      phone    mobile/src, mobile/app (.ts, .tsx)
//               padding*: n  margin*: n  gap: n  rowGap: n  columnGap: n
//
//    Tests (__tests__/, *.test.ts[x]) are never counted. The budget's exemptFiles (path globs:
//    `*` within one path segment, `**` across segments), each with its reason, are not counted
//    either, and a glob that matches no file fails so the list cannot go stale. True geometry
//    (halo centring, a drawn shape) may sit in a region that is not counted:
//
//      // spacing-exempt-begin: <reason>
//      …
//      // spacing-exempt-end
//
//    The count of each area must equal its budget: more is a new literal (use the tokens),
//    fewer means the budget is stale and --write-budget must lower it. --write / --write-budget
//    never raise a count.
//
// Comments are not counted by any ratchet.
//
// 2. Not a ratchet: the motion tokens' shape (design-tokens.json `motion`) and the pending display
//    cases (fixtures/pending.json) checked against them; see section 2 below.
//
// 3. Web UI colour literals (scripts/web-colour-budget.json), for the desktop web UI
//    (native/windows/web/src, .css / .ts / .tsx). Every surface, border, ink and accent is meant to
//    read a CSS custom property from src/theme/tokens.ts. This counts hardcoded hex (#rgb, #rgba,
//    #rrggbb, #rrggbbaa), rgb()/rgba() and hsl()/hsla() literals per file. Neutral black alpha
//    shadows inside CSS `box-shadow` declarations (`rgba(0, 0, 0, …)` / `rgb(0 0 0 / …)`) are not
//    counted, and the budget's exemptFiles (e.g. src/theme/**, src/icons/**) are not counted. A
//    file over its budget or outside it fails, and one under it is stale: lower it with --write.

import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';

const argv = process.argv.slice(2);
const WRITE = argv.includes('--write') || argv.includes('--write-budget');
const rootIndex = argv.indexOf('--root');
const ROOT = rootIndex >= 0 ? path.resolve(argv[rootIndex + 1]) : path.resolve(import.meta.dirname, '..');

const SKIP_DIRECTORIES = new Set(['node_modules', '__tests__']);
const TEST_FILE = /\.test\.[cm]?[jt]sx?$/;

function walk(relativeRoot, extensions, out) {
  const absolute = path.join(ROOT, relativeRoot);
  if (!fs.existsSync(absolute)) return out;
  for (const entry of fs.readdirSync(absolute, { withFileTypes: true })) {
    const relative = path.posix.join(relativeRoot, entry.name);
    if (entry.isDirectory()) {
      if (!SKIP_DIRECTORIES.has(entry.name)) walk(relative, extensions, out);
    } else if (extensions.includes(path.extname(entry.name)) && !TEST_FILE.test(entry.name)) {
      out.push(relative);
    }
  }
  return out;
}

/// Drops `//` and `/* */` comments while keeping every literal that may hold `//`, `/*` or a
/// quote: triple-quoted `"""…"""`, `@"…"` (`""` escapes, also `$@` / `@$`), regular `"…"`,
/// single-quoted `'…'` and template `` `…` `` literals. Each is matched from its
/// opening quote, so a comment marker inside one never starts a comment. A block comment keeps
/// its line breaks so line numbers stay put.
const LITERAL_OR_COMMENT =
  /("""[\s\S]*?""")|((?:\$@|@\$?)"(?:[^"]|"")*")|("(?:[^"\\\n]|\\.)*")|('(?:[^'\\\n]|\\.)+')|(`(?:[^`\\]|\\.)*`)|\/\/[^\n]*|\/\*[\s\S]*?\*\//g;
function stripComments(source) {
  return source.replace(LITERAL_OR_COMMENT, (match, raw, verbatim, plain, char, template) =>
    raw ?? verbatim ?? plain ?? char ?? template ?? match.replace(/[^\n]/g, ''));
}

function readText(relative) {
  return fs.readFileSync(path.join(ROOT, relative), 'utf8');
}

function readBudget(relative) {
  const absolute = path.join(ROOT, relative);
  if (!fs.existsSync(absolute)) return null;
  return JSON.parse(fs.readFileSync(absolute, 'utf8'));
}

const failures = [];
const fail = (message) => failures.push(message);
const sum = (values) => values.reduce((total, value) => total + value, 0);

// ── 1. Spacing literals (phone) ──────────────────────────────────────────────
const SPACING_BUDGET = 'scripts/spacing-literal-budget.json';
const NUMBER = String.raw`(-?\d+(?:\.\d+)?)`;
const LITERAL_SPACING = (value) => Math.abs(Number(value)) >= 2;

/// One count per raw number at least 2 where a spacing goes. A pattern's first group is the number.
const SPACING_AREAS = [
  {
    label: 'phone',
    roots: ['mobile/src', 'mobile/app'],
    extensions: ['.ts', '.tsx'],
    patterns: [
      { pattern: new RegExp(String.raw`\b(?:padding|margin)[A-Za-z]*\s*:\s*${NUMBER}(?![\w.])`, 'g') },
      { pattern: new RegExp(String.raw`\b(?:gap|rowGap|columnGap)\s*:\s*${NUMBER}(?![\w.])`, 'g') },
    ],
  },
];

function countSpacing(area, source) {
  let total = 0;
  for (const { pattern } of area.patterns) {
    for (const match of source.matchAll(pattern)) {
      if (LITERAL_SPACING(match[1])) total += 1;
    }
  }
  return total;
}

const REGION_BEGIN = '// spacing-exempt-begin';
const REGION_END = '// spacing-exempt-end';

/// Blanks the `// spacing-exempt-begin: <reason>` … `// spacing-exempt-end` regions (keeping
/// their line breaks) and returns what is left, with how many regions it found.
function dropExemptRegions(relative, source) {
  if (!source.includes('spacing-exempt-')) return { counted: source, regions: 0 };
  let counted = '';
  let rest = source;
  let regions = 0;
  for (;;) {
    const begin = rest.indexOf(REGION_BEGIN);
    const stray = rest.indexOf(REGION_END);
    if (stray >= 0 && (begin < 0 || stray < begin)) {
      fail(`${relative}: ${REGION_END} has no ${REGION_BEGIN} before it.`);
      break;
    }
    if (begin < 0) break;
    const lineEnd = rest.indexOf('\n', begin);
    const marker = rest.slice(begin, lineEnd < 0 ? rest.length : lineEnd);
    if (!/^\/\/ spacing-exempt-begin: \S/.test(marker)) fail(`${relative}: ${REGION_BEGIN} needs ": <reason>".`);
    const end = rest.indexOf(REGION_END, begin + REGION_BEGIN.length);
    if (end < 0) {
      fail(`${relative}: ${REGION_BEGIN} is never closed by ${REGION_END}.`);
      break;
    }
    counted += rest.slice(0, begin) + rest.slice(begin, end + REGION_END.length).replace(/[^\n]/g, '');
    rest = rest.slice(end + REGION_END.length);
    regions += 1;
  }
  return { counted: counted + rest, regions };
}

function globPattern(glob) {
  const escaped = glob.split(/(\*\*|\*)/).map((part) => {
    if (part === '**') return '.*';
    if (part === '*') return '[^/]*';
    return part.replace(/[.+?^${}()|[\]\\]/g, '\\$&');
  });
  return new RegExp('^' + escaped.join('') + '$');
}

const spacingBudget = readBudget(SPACING_BUDGET);
if (!spacingBudget || typeof spacingBudget.areas !== 'object' || spacingBudget.areas === null) {
  fail(`${SPACING_BUDGET} is missing or has no areas object.`);
} else {
  const exemptGlobs = Object.entries(spacingBudget.exemptFiles ?? {}).map(([glob, reason]) => ({
    glob,
    reason,
    pattern: globPattern(glob),
    matched: 0,
  }));
  const report = [];
  for (const area of SPACING_AREAS) {
    const files = {};
    let exemptLiterals = 0;
    let regions = 0;
    for (const root of area.roots) {
      for (const relative of walk(root, area.extensions, []).sort()) {
        const exemptBy = exemptGlobs.filter((entry) => entry.pattern.test(relative));
        for (const entry of exemptBy) entry.matched += 1;
        const raw = readText(relative).replace(/\r\n/g, '\n');
        const source = stripComments(raw);
        if (exemptBy.length > 0) {
          exemptLiterals += countSpacing(area, source);
          continue;
        }
        // Regions are found on the raw text (their markers are comments), then comments go.
        const split = dropExemptRegions(relative, raw);
        regions += split.regions;
        const value = countSpacing(area, stripComments(split.counted));
        exemptLiterals += countSpacing(area, source) - value;
        if (value > 0) files[relative] = value;
      }
    }
    report.push({ label: area.label, count: sum(Object.values(files)), files, exemptLiterals, regions, budget: spacingBudget.areas[area.label] });
  }

  for (const entry of exemptGlobs) {
    if (entry.matched === 0) fail(`${SPACING_BUDGET}: exemptFiles ${entry.glob} matches no file.`);
    if (!entry.reason) fail(`${SPACING_BUDGET}: exemptFiles ${entry.glob} gives no reason.`);
  }
  for (const label of Object.keys(spacingBudget.areas)) {
    if (!SPACING_AREAS.some((area) => area.label === label)) fail(`${SPACING_BUDGET}: unknown area ${label}.`);
  }

  const before = failures.length;
  const stale = [];
  for (const row of report) {
    if (typeof row.budget !== 'number') {
      if (WRITE) row.budget = row.count; // a new area starts at today's count
      else fail(`${SPACING_BUDGET}: no budget for ${row.label}.`);
    } else if (row.count > row.budget) {
      const top = Object.entries(row.files).sort(([, a], [, b]) => b - a).slice(0, 10)
        .map(([file, value]) => `    ${value}  ${file}`).join('\n');
      fail(`${row.label}: ${row.count} raw spacing literals, budget ${row.budget}. Use the spacing scale or a named inset (theme spacing) instead.\n${top}`);
    } else if (row.count < row.budget) {
      stale.push(row);
    }
  }
  if (WRITE && failures.length === before) {
    const areas = Object.fromEntries(report.map((row) => [row.label, Math.min(row.budget, row.count)]));
    fs.writeFileSync(path.join(ROOT, SPACING_BUDGET), JSON.stringify({ ...spacingBudget, areas }, null, 2) + '\n');
    for (const row of report) row.budget = areas[row.label];
    stale.length = 0;
    console.log(`spacing-literal budget written: ${Object.entries(areas).map(([label, value]) => `${label} ${value}`).join(', ')}.`);
  }
  for (const row of stale) {
    fail(`${row.label}: ${row.count} raw spacing literals, budget ${row.budget}. Lower the budget: node scripts/check-design-tokens.js --write-budget`);
  }
  console.log('spacing literals per area:');
  for (const row of report) {
    console.log(`  ${row.label.padEnd(8)} ${row.count} / budget ${row.budget ?? '-'} in ${Object.keys(row.files).length} files (exempt: ${row.exemptLiterals} literals, ${row.regions} regions)`);
  }
}

// ── 2. Motion tokens (web, phone) ────────────────────────────────────────────
// Not a ratchet: the shape of design-tokens.json `motion`, which the web theme/tokens and the
// phone theme mirror key for key. Durations are whole milliseconds;
// `easing` is a cubic-bezier [x1, y1, x2, y2] whose x values lie in [0, 1]. The display cases of
// native/contracts/fixtures/pending.json are computed with pendingShowAfter and pendingMinVisible,
// so they are checked against them here (docs/interaction.md).
const TOKENS_FILE = 'native/contracts/fixtures/design-tokens.json';
const PENDING_FILE = 'native/contracts/fixtures/pending.json';
const MOTION_DURATIONS = ['quick', 'standard', 'scroll', 'pendingShowAfter', 'pendingMinVisible', 'highlight'];
const MOTION_KEYS = [...MOTION_DURATIONS, 'easing'];

/// The pending display rule (docs/interaction.md): shown once pending has lasted showAfter, kept at
/// least minVisible once shown, never shown when it ended by showAfter. A failed action is pending
/// before endedAt; from endedAt on its error shows at once, with no minVisible hold (endedAt null
/// is invalid for a failure and reads as now).
function pendingVisible({ startedAt, endedAt, now, failed }, showAfter, minVisible) {
  const shownAt = startedAt + showAfter;
  if (failed) return now >= (endedAt ?? now) || now >= shownAt;
  if (now < shownAt) return false;
  if (endedAt === null) return true;
  if (endedAt <= shownAt) return false;
  return now < endedAt || now <= shownAt + minVisible;
}

const tokensPresent = fs.existsSync(path.join(ROOT, TOKENS_FILE));
if (!tokensPresent && rootIndex < 0) fail(`${TOKENS_FILE} is missing.`);
if (tokensPresent) {
  const motion = readBudget(TOKENS_FILE).motion;
  const before = failures.length;
  if (typeof motion !== 'object' || motion === null || Array.isArray(motion)) {
    fail(`${TOKENS_FILE}: no motion object.`);
  } else {
    const keys = Object.keys(motion);
    for (const key of MOTION_KEYS) if (!keys.includes(key)) fail(`${TOKENS_FILE}: motion.${key} is missing.`);
    for (const key of keys) if (!MOTION_KEYS.includes(key)) fail(`${TOKENS_FILE}: motion.${key} is not a motion token (${MOTION_KEYS.join(', ')}).`);
    for (const key of MOTION_DURATIONS) {
      if (key in motion && !(Number.isInteger(motion[key]) && motion[key] >= 0)) fail(`${TOKENS_FILE}: motion.${key} must be whole milliseconds, not ${JSON.stringify(motion[key])}.`);
    }
    const easing = motion.easing;
    if ('easing' in motion) {
      if (!Array.isArray(easing) || easing.length !== 4 || !easing.every((value) => typeof value === 'number' && Number.isFinite(value))) {
        fail(`${TOKENS_FILE}: motion.easing must be four numbers [x1, y1, x2, y2], not ${JSON.stringify(easing)}.`);
      } else if (![easing[0], easing[2]].every((x) => x >= 0 && x <= 1)) {
        fail(`${TOKENS_FILE}: motion.easing x1 and x2 must lie in [0, 1], not ${JSON.stringify(easing)}.`);
      }
    }
  }
  if (failures.length === before && fs.existsSync(path.join(ROOT, PENDING_FILE))) {
    const display = readBudget(PENDING_FILE).display ?? [];
    if (!Array.isArray(display) || display.length === 0) fail(`${PENDING_FILE}: no display cases.`);
    for (const [index, entry] of (Array.isArray(display) ? display : []).entries()) {
      const got = pendingVisible({ ...entry, endedAt: entry.endedAt ?? null }, motion.pendingShowAfter, motion.pendingMinVisible);
      if (got !== entry.expectVisible) fail(`${PENDING_FILE}: display[${index}] (${entry.name ?? 'unnamed'}) expects ${entry.expectVisible}, the rule with the motion tokens gives ${got}.`);
    }
  } else if (failures.length === before && rootIndex < 0) {
    fail(`${PENDING_FILE} is missing.`);
  }
  if (failures.length === before) console.log(`motion tokens: ${MOTION_KEYS.length} keys hold; pending display cases agree with them.`);
}

// ── 3. Colour literals (desktop web UI) ──────────────────────────────────────
const WEB_COLOUR_BUDGET = 'scripts/web-colour-budget.json';
const WEB_COLOUR_ROOT = 'native/windows/web/src';
const WEB_COLOUR_EXTENSIONS = ['.css', '.ts', '.tsx'];

const CSS_LITERAL_OR_COMMENT = /("(?:[^"\\\n]|\\.)*")|('(?:[^'\\\n]|\\.)*')|\/\*[\s\S]*?\*\//g;
function stripCssComments(source) {
  return source.replace(CSS_LITERAL_OR_COMMENT, (match, doubleQuoted, singleQuoted) =>
    doubleQuoted ?? singleQuoted ?? match.replace(/[^\n]/g, ''));
}

// Neutral black alpha shadows inside CSS `box-shadow` declarations (e.g. `box-shadow: 0 1px 1px rgba(0, 0, 0, .05)`
// or `rgb(0 0 0 / 12%)`) are elevation shadows rather than palette tokens. Coloured shadows and `rgba(0, 0, 0, …)`
// outside `box-shadow` still count.
function stripBoxShadowBlackAlpha(css) {
  return css.replace(/(?<![0-9A-Za-z_-])box-shadow\s*:[^;{}]+/gi, (declaration) =>
    declaration
      .replace(/\brgba\(\s*0\s*,\s*0\s*,\s*0\s*,\s*(?:\d+(?:\.\d+)?%|0?\.\d+|1(?:\.0+)?|0)\s*\)/gi, ' ')
      .replace(/\brgb\(\s*0\s+0\s+0\s*\/\s*(?:\d+(?:\.\d+)?%|0?\.\d+|1(?:\.0+)?|0)\s*\)/gi, ' '));
}

const WEB_COLOUR_PATTERNS = [
  /(?<![0-9A-Za-z_-])#(?:[0-9A-Fa-f]{8}|[0-9A-Fa-f]{6}|[0-9A-Fa-f]{4}|[0-9A-Fa-f]{3})(?![0-9A-Za-z_-])/g,
  /\b(?:rgba?|hsla?)\s*\(/gi,
];

function countWebColours(relative) {
  const raw = readText(relative);
  const stripped = relative.endsWith('.css')
    ? stripBoxShadowBlackAlpha(stripCssComments(raw))
    : stripComments(raw);
  return WEB_COLOUR_PATTERNS.reduce((total, pattern) => total + (stripped.match(pattern)?.length ?? 0), 0);
}

const webColourBudgetFile = readBudget(WEB_COLOUR_BUDGET);
const webSourceFiles = walk(WEB_COLOUR_ROOT, WEB_COLOUR_EXTENSIONS, []).sort();
if (!webColourBudgetFile && rootIndex < 0) {
  fail(`${WEB_COLOUR_BUDGET} is missing.`);
} else if (webColourBudgetFile || webSourceFiles.length > 0) {
  const budget = webColourBudgetFile ?? { exemptFiles: {}, files: {} };
  const exemptGlobs = Object.entries(budget.exemptFiles ?? {}).map(([glob, reason]) => ({
    glob,
    reason,
    pattern: globPattern(glob),
    matched: 0,
  }));
  const allowed = budget.files ?? {};
  const counts = {};
  for (const relative of webSourceFiles) {
    const exemptBy = exemptGlobs.filter((entry) => entry.pattern.test(relative));
    for (const entry of exemptBy) entry.matched += 1;
    if (exemptBy.length > 0) continue;
    const value = countWebColours(relative);
    if (value > 0) counts[relative] = value;
  }
  for (const entry of exemptGlobs) {
    if (entry.matched === 0) fail(`${WEB_COLOUR_BUDGET}: exemptFiles ${entry.glob} matches no file.`);
    if (!entry.reason) fail(`${WEB_COLOUR_BUDGET}: exemptFiles ${entry.glob} gives no reason.`);
  }
  const over = [];
  for (const [file, value] of Object.entries(counts)) {
    const limit = allowed[file] ?? 0;
    if (value > limit) {
      over.push(`${file}: ${value} web colour literals, budget ${limit}. Use a design-token CSS variable (src/theme/tokens.ts) instead.`);
    }
  }
  failures.push(...over);
  const total = sum(Object.values(counts));
  const budgetTotal = sum(Object.values(allowed));
  if (WRITE && over.length === 0 && webColourBudgetFile) {
    const files = Object.fromEntries(Object.entries(counts).sort(([a], [b]) => a.localeCompare(b)));
    fs.writeFileSync(path.join(ROOT, WEB_COLOUR_BUDGET), JSON.stringify({ ...webColourBudgetFile, files }, null, 2) + '\n');
    console.log(`web-colour budget written: ${total} web colour literals in ${Object.keys(files).length} files (was ${budgetTotal}).`);
  } else {
    for (const [file, limit] of Object.entries(allowed)) {
      if ((counts[file] ?? 0) < limit) {
        fail(`${file}: ${counts[file] ?? 0} web colour literals, budget ${limit}. Lower the budget: node scripts/check-design-tokens.js --write`);
      }
    }
    console.log(`colour literals (web): ${total} in ${Object.keys(counts).length} files (budget ${budgetTotal}, exempt ${exemptGlobs.length} globs).`);
  }
}

if (failures.length > 0) {
  for (const message of failures) console.error('✗ ' + message);
  if (WRITE) console.error('--write never raises a budget.');
  process.exit(1);
}
console.log('✓ design-token ratchets hold.');

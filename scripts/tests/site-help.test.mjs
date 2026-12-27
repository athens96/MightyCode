// The website and the installed apps must lead to the same localized help.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';

const root = path.resolve(import.meta.dirname, '../..');
const read = (file) => fs.readFileSync(path.join(root, file), 'utf8');
const { base, cases } = JSON.parse(read('native/contracts/fixtures/help-site.json'));

test('website help redirects use the app URLs and preserve article paths and image paths', () => {
  const rules = read('site/_redirects').split(/\r?\n/).filter((line) => line.startsWith('/help'));
  const expected = [['/help', base + '/'], ['/help/', base + '/']];
  for (const { language, url } of cases) expected.push(['/help/' + language, url]);
  const entries = rules.map((line) => line.trim().split(/\s+/));
  assert.deepEqual(entries.pop(), ['/help/*', base + '/:splat', '302']);
  assert.deepEqual(new Set(entries.map((row) => row.join(' '))), new Set(expected.map(([from, to]) => from + ' ' + to + ' 302')));
  assert.equal(entries.length, expected.length);
  assert.match(read('site/.assetsignore'), /^help\/$/m, 'offline copies should stay out of the website deployment');
});

test('the website’s section links work in each language of the app help', (t) => {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), 'website-help-'));
  t.after(() => fs.rmSync(out, { recursive: true, force: true }));
  execFileSync(process.execPath, ['scripts/help/build.mjs', '--out', out], { cwd: root });
  const html = read('site/index.html') + read('site/about.html');
  const sections = new Set([...html.matchAll(/data-docs-hash="#([^"]+)"/g)].map((match) => match[1]));
  assert.ok(sections.size);
  for (const { language } of cases) {
    const page = fs.readFileSync(path.join(out, language, 'index.html'), 'utf8');
    for (const id of sections) assert.ok(page.includes('id="' + id + '"'), language + '/#' + id);
  }
});

// node --test scripts/tests/install-web.test.mjs
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'

const repo = join(import.meta.dirname, '../..')
for (const project of ['web', 'auth']) {
  test('clean ' + project + ' install uses the locked versions and leaves the source tree alone', (t) => {
    const sandbox = mkdtempSync(join(tmpdir(), 'mighty-web-check-'))
    t.after(() => rmSync(sandbox, { recursive: true, force: true }))
    const dest = join(sandbox, project)
    const install = join(sandbox, 'scripts/install-web.mjs')
    mkdirSync(join(sandbox, 'scripts'))
    mkdirSync(dest)
    copyFileSync(join(repo, 'scripts/install-web.mjs'), install)
    const source = join(repo, project, 'package-lock.json')
    const lock = join(dest, 'package-lock.json')
    copyFileSync(source, lock)
    execFileSync(process.execPath, [install, project], {
      cwd: sandbox,
      env: { ...process.env, npm_config_prefer_offline: 'true' },
    })
    assert.equal(existsSync(join(dest, 'package.json')), false)
    assert.deepEqual(readFileSync(lock), readFileSync(source))
    const { packages } = JSON.parse(readFileSync(lock, 'utf8'))
    const { dependencies, devDependencies } = packages['']
    if (project === 'auth') assert.equal(Object.keys(dependencies ?? {}).length, 0)
    for (const name of Object.keys({ ...dependencies, ...devDependencies })) {
      const path = 'node_modules/' + name
      const installed = join(dest, path, 'package.json')
      assert.equal(JSON.parse(readFileSync(installed, 'utf8')).version, packages[path].version, name)
    }
    // MC-634: nothing npm installed is newer than its list, as after an ordinary npm ci.
    const modules = join(dest, 'node_modules')
    const written = lstatSync(join(modules, '.package-lock.json')).mtimeMs
    const newer = readdirSync(modules, { recursive: true }).filter((entry) => lstatSync(join(modules, entry)).mtimeMs > written)
    assert.deepEqual(newer, [])
  })
}

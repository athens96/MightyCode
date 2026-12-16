// Lockfiles are the dependency lists for the browser and account server.
// Give npm ci a disposable project with no lifecycle or test scripts.
import { execSync } from 'node:child_process'
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const [project, option, ...extra] = process.argv.slice(2)
if (!['web', 'auth'].includes(project) || (option && option !== '--omit=dev') || extra.length) {
  throw new Error('Usage: node scripts/install-web.mjs web|auth [--omit=dev]')
}

const root = join(import.meta.dirname, '..', project)
const lock = readFileSync(join(root, 'package-lock.json'))
const { name, version, engines, dependencies, devDependencies } = JSON.parse(lock).packages['']
if (name !== 'mightycode-' + project || !dependencies) throw new Error('Unexpected dependency list for ' + project)

const stage = mkdtempSync(join(tmpdir(), 'mighty-web-install-'))
try {
  writeFileSync(join(stage, 'package-lock.json'), lock)
  writeFileSync(join(stage, 'package.json'), JSON.stringify({ name, version, engines, dependencies, devDependencies }))
  const mode = option === '--omit=dev' ? '--omit=dev' : '--include=dev'
  execSync('npm ci --ignore-scripts --no-audit --no-fund ' + mode, { cwd: stage, stdio: 'inherit' })

  // Only replace this project's generated dependencies after npm has verified the lock.
  const modules = join(root, 'node_modules')
  rmSync(modules, { recursive: true, force: true })
  cpSync(join(stage, 'node_modules'), modules, { recursive: true, verbatimSymlinks: true })
} finally {
  rmSync(stage, { recursive: true, force: true })
}

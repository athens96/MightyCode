// Lockfiles are the dependency lists for the browser and the account API tests.
// Give npm ci a disposable project with no lifecycle or test scripts.
import { execSync } from 'node:child_process'
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const [project, ...extra] = process.argv.slice(2)
if (!['web', 'auth'].includes(project) || extra.length) {
  throw new Error('Usage: node scripts/install-web.mjs web|auth')
}

const root = join(import.meta.dirname, '..', project)
const lock = readFileSync(join(root, 'package-lock.json'))
const { name, version, engines, dependencies, devDependencies } = JSON.parse(lock).packages['']
if (name !== 'mightycode-' + project || !(project === 'auth' ? devDependencies : dependencies)) {
  throw new Error('Unexpected dependency list for ' + project)
}

const stage = mkdtempSync(join(tmpdir(), 'mighty-web-install-'))
try {
  writeFileSync(join(stage, 'package-lock.json'), lock)
  writeFileSync(join(stage, 'package.json'), JSON.stringify({ name, version, engines, dependencies, devDependencies }))
  execSync('npm ci --ignore-scripts --no-audit --no-fund --include=dev', { cwd: stage, stdio: 'inherit' })

  // Only replace this project's generated dependencies after npm has verified the lock.
  const modules = join(root, 'node_modules')
  rmSync(modules, { recursive: true, force: true })
  // npm writes its own list last, and the app takes a file that is newer for a person's work (MC-634): so does this copy.
  const list = join(stage, 'node_modules', '.package-lock.json')
  const installed = readFileSync(list)
  rmSync(list)
  cpSync(join(stage, 'node_modules'), modules, { recursive: true, verbatimSymlinks: true })
  writeFileSync(join(modules, '.package-lock.json'), installed)
} finally {
  rmSync(stage, { recursive: true, force: true })
}

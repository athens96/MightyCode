import test from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { Store, random } from '../src/store.ts'
import { snapshot } from '../src/snapshot.ts'

test('online backup includes WAL data and restore refuses to overwrite an existing database', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'mighty-account-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const original = join(root, 'account.sqlite'),
    copy = join(root, 'backup.sqlite'),
    restore = join(root, 'restored.sqlite')
  const store = new Store(original)
  const user = random()
  try {
    store.run('INSERT INTO accounts VALUES(?,?,?,?,?)', user, random(), random(), random(), 0)
    store.start(user)
    await snapshot(original, copy)
    store.run('DELETE FROM accounts WHERE id=?', user)
    await assert.rejects(snapshot(copy, original))
    assert.equal(store.one('SELECT 1 FROM accounts'), undefined)
  } finally {
    store.db.close()
  }
  await snapshot(copy, restore)
  const result = new Store(restore)
  try {
    assert.equal(result.one('SELECT id FROM accounts')?.id, user)
    assert.equal(result.one('SELECT account FROM sessions')?.account, user)
    assert.equal(result.one('PRAGMA integrity_check')?.integrity_check, 'ok')
  } finally {
    result.db.close()
  }
})

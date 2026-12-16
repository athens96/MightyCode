import { backup, DatabaseSync } from 'node:sqlite'
import { randomUUID } from 'node:crypto'
import { linkSync, rmSync, statSync } from 'node:fs'

// The running service never mounts the backup directory. Restore goes to a new location only.
export async function snapshot(source: string, destination: string) {
  if (!statSync(source).isFile()) throw new Error('Expected an existing database')
  const temporary = destination + '.' + randomUUID()
  const db = new DatabaseSync(source, { readOnly: true })
  try {
    await backup(db, temporary)
    const copy = new DatabaseSync(temporary, { readOnly: true })
    try {
      if (
        copy.prepare('PRAGMA integrity_check').get()?.integrity_check !== 'ok' ||
        copy.prepare('PRAGMA foreign_key_check').get()
      )
        throw new Error('Snapshot failed integrity check')
      for (const name of ['accounts', 'hosts', 'devices', 'sessions', 'linking', 'consumed', 'audit']) {
        copy.prepare('SELECT 1 FROM ' + name + ' LIMIT 1').get()
      }
    } finally {
      copy.close()
    }
    linkSync(temporary, destination)
  } finally {
    db.close()
    for (const suffix of ['', '-wal', '-shm']) rmSync(temporary + suffix, { force: true })
  }
}
if (import.meta.main) {
  process.umask(0o077)
  const [, , action, source, destination] = process.argv
  if ((action !== 'backup' && action !== 'restore') || !source || !destination)
    throw new Error('Use backup|restore source new-file')
  await snapshot(source, destination)
}

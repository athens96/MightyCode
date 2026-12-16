import { backup, DatabaseSync } from 'node:sqlite'
import { randomUUID } from 'node:crypto'
import { existsSync, linkSync, rmSync, statSync } from 'node:fs'

// The running service never mounts the backup directory. Restore goes to a new location only.
export async function snapshot(source: string, destination: string, action: 'backup' | 'restore' = 'backup') {
  const suffixes = ['', '-wal', '-shm', '-journal']
  const occupied = () => suffixes.some((suffix) => existsSync(destination + suffix))
  if (occupied()) throw new Error('Use a new database path without existing journals')
  if (!statSync(source).isFile()) throw new Error('Expected an existing database')
  const temporary = destination + '.' + randomUUID()
  const db = new DatabaseSync(source, { readOnly: true })
  try {
    await backup(db, temporary)
    const copy = new DatabaseSync(temporary, { readOnly: action === 'backup' })
    try {
      if (action === 'restore') {
        // Only the new file is published, so commit on that file and never depend on a sidecar.
        // Keep the family and key IDs long enough for linked hosts to learn the revocations.
        copy.exec(`PRAGMA journal_mode=DELETE;
          PRAGMA secure_delete=ON;
          BEGIN IMMEDIATE;
          UPDATE sessions SET revoked=unixepoch() WHERE revoked IS NULL;
          UPDATE devices SET revoked=unixepoch() WHERE revoked IS NULL;
          DELETE FROM linking;
          COMMIT;`)
      }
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
    if (occupied()) throw new Error('Database destination is no longer empty')
    linkSync(temporary, destination)
  } finally {
    db.close()
    for (const suffix of suffixes) rmSync(temporary + suffix, { force: true })
  }
}
if (import.meta.main) {
  process.umask(0o077)
  const [, , action, source, destination] = process.argv
  if ((action !== 'backup' && action !== 'restore') || !source || !destination)
    throw new Error('Use backup|restore source new-file')
  await snapshot(source, destination, action)
}

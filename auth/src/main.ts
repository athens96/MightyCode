import { createPrivateKey } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { accountServer, listening } from './server.ts'
import { Store } from './store.ts'

process.umask(0o077)
const { WEB_ORIGIN, MC_SIGNING_KEY, MC_DATABASE } = process.env
if (!WEB_ORIGIN || !MC_SIGNING_KEY || !MC_DATABASE)
  throw new Error('WEB_ORIGIN, MC_SIGNING_KEY and MC_DATABASE are required')
const store = new Store(MC_DATABASE)
const key = createPrivateKey(readFileSync(MC_SIGNING_KEY))
const { host, port, trustProxy } = listening(process.env)
const server = accountServer({ store, origin: WEB_ORIGIN, key, trustProxy })
server.listen(port, host)
for (const name of ['SIGTERM', 'SIGINT']) process.once(name, () => server.close(() => store.db.close()))

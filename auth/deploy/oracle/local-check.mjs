// Uses only loopback. No trust store changes, real passkeys, DNS lookups, external hosts or OCI access.
import { generateKeyPairSync } from 'node:crypto'
import { execFileSync,spawn } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join,resolve } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
import { once } from 'node:events'
import { accountServer } from '../../src/server.ts'
import { Store } from '../../src/store.ts'
import { verify } from './verify.mjs'

const port=Number(process.env.PORT||4256), backend=Number(process.env.MIGHTY_PORT||41010)
const home=mkdtempSync(join(tmpdir(),'mc-web-'))
const host='web.example.test:'+port, origin='https://'+host
const store=new Store(join(home,'account.sqlite'))
const server=accountServer({store,origin,key:generateKeyPairSync('ec',{namedCurve:'prime256v1'}).privateKey,behindCaddy:true})
const web=resolve(import.meta.dirname,'../../../web/dist')
const caddy=process.env.CADDY||'caddy'
let proxy
try{
  const env={...process.env,XDG_DATA_HOME:home,XDG_CONFIG_HOME:home,WEB_HOST:host,RELEASE:'candidate'}
  const config=readFileSync(join(import.meta.dirname,'Caddyfile'),'utf8')
    .replace('admin off','admin off\n\tauto_https disable_redirects\n\tskip_install_trust')
    .replace('root * /srv','bind 127.0.0.1\n\ttls cert.pem key.pem\n\troot * "'+web+'"')
    .replace('auth:8080','127.0.0.1:'+backend)
  writeFileSync(join(home,'Caddyfile'),config)
  writeFileSync(join(home,'openssl.cnf'),'[req]\ndistinguished_name=dn\nx509_extensions=ext\n[dn]\n[ext]\nsubjectAltName=DNS:web.example.test\n')
  execFileSync('openssl',['req','-x509','-nodes','-newkey','rsa:2048','-days','1','-subj','/CN=web.example.test',
    '-config','openssl.cnf','-out','cert.pem','-keyout','key.pem'],{cwd:home,stdio:'pipe'})
  server.listen(backend,'127.0.0.1')
  await once(server,'listening')
  proxy=spawn(caddy,['run','--config','Caddyfile'],{env,cwd:home,stdio:'ignore'})
  await once(proxy,'spawn')
  const local={hostname:'127.0.0.1',ca:readFileSync(join(home,'cert.pem'))}
  for(let retry=0;;retry++){
    if(proxy.exitCode!==null)throw new Error('Caddy did not start')
    try {await verify(origin,'candidate',local);break}
    catch(error){if(error.code!=='ECONNREFUSED'||retry===30)throw error;await wait(100)}
  }
  console.log('Local HTTPS web build and real account server passed')
}finally{
  if(proxy?.pid && proxy.exitCode===null){const end=once(proxy,'exit');proxy.kill('SIGTERM');await end}
  if(server.listening){server.close();server.closeAllConnections()}
  store.db.close()
  rmSync(home,{recursive:true,force:true})
}

// Takes the film's pictures: the real desktop page and web client, in Korean and dark, over the demo data (demo.mjs).
//   node capture.mjs [name…]   → out/shots/<name>.png
import { createRequire } from 'node:module'
import { mkdirSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import * as demo from './demo.mjs'

const here = import.meta.dirname
const repo = resolve(here, '../..')
const page = join(repo, 'native/windows/web')
const shots = join(here, 'out/shots')
mkdirSync(shots, { recursive: true })
const chrome = process.env.MIGHTY_CHROME_FOR_TESTING
if (!chrome) throw new Error('MIGHTY_CHROME_FOR_TESTING is not set')

const names = { claude: 'Claude', codex: 'Codex', gemini: 'Antigravity' }
const words = { running: ['run', '실행 중'], completed: ['done', '완료'], idle: ['idle', '대기'] }
const none = { questions: 0, permissions: 0, errors: 0, running: 0, done: 0, stopped: 0, idle: 0 }

/** The frame around the panes, as the app's host words it. */
function shell(sessions, active, layout, bots, extra) {
  const panes = sessions.map((s) => {
    const [tone, word] = words[s.status]
    return { id: s.id, workspaceId: s.workspaceId, title: s.title, help: s.title, kind: s.kind, provider: s.provider, beta: false, tone, word, settled: tone !== 'run',
      agent: s.provider, agentLabel: names[s.provider], meta: '· 방금', tabMark: true, waiting: 0, dashMeta: '· 방금', activityError: false }
  })
  const count = (list) => ({ ...none, running: list.filter((s) => s.status === 'running').length, done: list.filter((s) => s.status === 'completed').length })
  const spaces = [['event', '행사 안내', '~/projects/event-page'], ['shop', '쇼핑몰 API', '~/projects/shop-api'], ['docs', '도움말', '~/projects/docs']]
  return {
    version: '0.8.13', dialogOpen: false, setupNeeded: false, entry: count(sessions), panes, bots,
    workspaces: spaces.map(([id, name, path]) => ({ id, name, path, local: true, counts: count(sessions.filter((s) => s.workspaceId === id)), expanded: id === 'event',
      items: sessions.filter((s) => s.workspaceId === id).map((s) => ({ type: 'pane', id: s.id, depth: ['codex', 'gemini'].includes(s.id) ? 1 : 0 })) })),
    header: { id: 'event', name: '행사 안내', path: '~/projects/event-page', filesEnabled: true, filesHelp: '파일', workMapEnabled: true, workMapHelp: '작업 지도' },
    layout: { workspaceId: 'event', mode: 'tabs', root: layout },
    status: { machine: '', panes: `창 ${sessions.length}개`, running: `실행 ${count(sessions).running}개`, updateHelp: '', setup: false, chipsTitle: '사용량', chipsTooltip: '사용량' },
    ...extra,
  }
}
const leaf = (id, sessionIds, selectedSessionId = sessionIds[0]) => ({ id, kind: 'tabs', sessionIds, selectedSessionId, ratio: 0.5, children: [] })
const split = (id, axis, ratio, ...children) => ({ id, kind: 'split', axis, ratio, sessionIds: [], children })

const composer = (s, draft) => {
  const running = s.status === 'running'
  return { kind: 'composer', state: {
    paneId: s.id, kind: 'claude', busy: running, starting: false, stopping: false, canSend: !running, checkingModels: false, attachmentsLoading: false,
    placeholderKey: running ? 'composer.placeholder.busyQueue' : 'composer.placeholder.idle', blocked: null, install: false, hold: null, primary: running ? 'stop' : 'send', primaryEnabled: running || !!draft,
    worktree: false, worktreeEnabled: false, queue: { held: [], items: [], waitsOnBackground: null }, attachments: [], attachmentError: null, attachmentsAllowed: true,
    pills: { provider: s.provider, model: '기본', modelTip: '', showsEffort: false, effort: '', effortEnabled: false, effortTip: '', permission: '자동', permissionHelp: '', unlocked: false,
      showsFast: false, fast: false, fastEnabled: false, moreOn: false, contextPercent: null, resuming: false },
    header: { word: words[s.status][1], tone: words[s.status][0], timed: false, rest: '', help: '' }, worktreeAgents: [],
  } }
}

const bots = (stage) => [
  { id: 'bot', handle: '아침이', workspace: '행사 안내', workspaceId: 'event', jobs: 2, instructed: true, nextJob: '아침 신청 정리', nextWhen: '0 9 * * 1-5', nextRun: demo.botHome(stage).jobs[0].next,
    ...(stage === 2 ? { report: demo.botReport } : {}) },
]
const botPane = (status) => ({ id: 'bot', workspaceId: 'event', title: '아침 정리 봇', kind: 'claude', provider: 'claude', status, model: 'default', createdAt: demo.at(0), draft: '', logs: [], settings: {} })
const loopPane = (status) => ({ ...botPane(status), id: 'loopbot', title: '신청 화면 루프' })

/** Every desktop picture: the panes, when it is, and what the page is asked to show. */
const scenes = {}
const both = leaf('g1', ['lead'])
const idle = { id: 'lead', workspaceId: 'event', title: '행사 안내 페이지', kind: 'claude', provider: 'claude', status: 'idle', model: 'default', createdAt: demo.at(0), logs: [], graphRuns: [], graphSizesLayout: 1,
  settings: { effort: 'default', permissionMode: 'auto', maxTurns: null, maxBudgetUsd: null } }
for (let i = 0; i <= 8; i++) scenes['type-' + i] = { now: 0, panes: [{ ...idle, draft: demo.REQUEST.slice(0, Math.round((demo.REQUEST.length * i) / 8)) }], layout: both }
for (const now of [10, 30, 70, 118, 160]) {
  scenes['team-' + now] = { now, panes: [demo.lead(now), demo.codex(now), demo.gemini(now)],
    layout: split('root', 'horizontal', 0.56, leaf('g1', ['lead']), split('right', 'vertical', 0.5, leaf('g2', ['codex']), leaf('g3', ['gemini']))) }
}
for (let ok = 0; ok <= 6; ok++) scenes['ouro-' + ok] = { ouro: true, out: 1, now: 60 + ok * 40, panes: [demo.ouroboros(ok), demo.lead(430)], active: 'ouro', layout: leaf('g1', ['lead', 'ouro'], 'ouro') }
for (const now of [5, 30, 60, 125, 200, 255, 290, 360, 405, 432]) scenes['flow-' + now] = { now, out: 5, panes: [demo.lead(now), demo.codex(now), demo.gemini(now)], layout: leaf('g1', ['lead', 'codex', 'gemini'], 'lead') }
for (const now of [60, 245, 300, 425, 500, 570, 610]) scenes['loop-' + now] = { now, loop: now, panes: [loopPane(now >= 600 ? 'completed' : 'running'), demo.lead(430)], active: 'loopbot', layout: leaf('g1', ['loopbot', 'lead'], 'loopbot') }
for (const stage of [0, 1, 2]) scenes['bot-' + stage] = { at: demo.botNow(stage), bot: stage, panes: [demo.botPane(stage), demo.lead(430)], active: 'bot', layout: leaf('g1', ['bot', 'lead'], 'bot') }

// The whole diagram, on a tall page without the side bar, for the camera to travel over.
scenes['map-432'] = { now: 432, map: true, out: 2, size: { width: 1280, height: 1560 }, panes: [demo.lead(432)], layout: both }

/** The phone and the browser, away from the desk. */
const remote = {}
const small = { width: 390, height: 780 }
const place = (section, sessionId) => ({ section, ...(sessionId ? { sessionId } : {}) })
remote['phone-list'] = { now: 262, size: small, route: place('inbox') }
remote['phone-ask'] = { now: 262, size: small, route: place('inbox', 'lead') }
for (const now of [290, 360, 432]) remote['phone-flow-' + now] = { now, out: 3, size: small, route: place('workspaces', 'lead') }
for (const now of [290, 360, 432]) remote['web-flow-' + now] = { now, size: { width: 1280, height: 720 }, route: place('workspaces', 'lead') }

function replies(scene, { session: lead, mighty }) {
  const asking = scene.route.section === 'inbox'
  const panes = [lead, demo.codex(scene.now), demo.gemini(scene.now)]
  const head = (s, waits) => ({ id: s.id, workspaceId: 'event', title: s.title, provider: s.provider, status: s.status, revision: 1, pendingPermissions: waits ? 1 : 0, pendingQuestions: 0, queued: 0, updatedAt: demo.at(scene.now - 20),
    row: { tone: waits ? 'wait' : words[s.status][0], settled: !waits && s.status !== 'running', beta: false, meta: '· 방금', agent: s.provider, agentLabel: names[s.provider], ...(waits ? { wait: '승인 대기' } : {}) } })
  const state = (waits) => ({ protocol: 1, revision: 1, loopsRevision: 1, workspaces: [{ id: 'event', name: '행사 안내' }, { id: 'shop', name: '쇼핑몰 API' }, { id: 'docs', name: '도움말' }], sessions: panes.map((s) => head(s, waits && s.id === 'lead')) })
  const permission = { id: 'ask', runId: 'r1', toolName: 'Bash', title: '명령 실행', headline: '미리보기 주소에 새 안내 페이지 올리기', summary: '', canAllow: true, receivedAt: demo.at(scene.now - 12),
    fields: [{ label: '명령', value: 'npm run deploy:preview' }] }
  const detail = (s, waits) => ({ protocol: 1, revision: 1, session: head(s, waits), entries: [], permissions: waits ? [permission] : [], queued: [],
    composer: { model: '기본', permission: '자동', unlocked: false, showsEffort: false, effort: '', showsFast: false, fast: false } })
  const { kind, paneId, ...model } = mighty
  return {
    computer: { serverId: '3f9c1e'.padEnd(64, '0'), name: '작업실', platform: 'darwin', publicKey: 'hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=', lastSeen: Date.parse(demo.at(scene.now)) },
    route: scene.route,
    replies: {
      '/m1/info': { protocol: 1, web: 1, capabilities: ['flow', 'flowTimeline', 'loops'], agents: ['claude', 'codex', 'gemini'], appVersion: '0.8.13', access: { read: true, execute: true, respond: true } },
      '/m1/state': state(asking), '/m1/loops': { enabled: true, loops: [] },
      ...Object.fromEntries(panes.map((s) => ['/m1/sessions/' + s.id, detail(s, asking && s.id === 'lead')])),
      '/m1/sessions/lead/mighty': { protocol: 1, revision: 1, session: lead, mighty: { older: [], timeline: null, ...model }, trimmed: 0 },
    },
  }
}

function messages(scene, projected) {
  const list = projected.map((p) => p.session)
  const active = scene.active ?? 'lead'
  const snapshot = {
    version: 1, layout: 'grid', theme: 'dark', sidebarWidth: 252, sidebarCollapsed: !!scene.map, statusLineEnabled: false, completionNotificationsEnabled: true, claudeDirectUsageLookupEnabled: false,
    appUpdateAutoCheck: false, languagePreference: 'ko', settingsPane: 'general', botsEnabled: true, mobileRemote: { enabled: false, relayURL: '', allowLegacyPhones: false, directEnabled: false, directPort: 0 },
    workspaces: [['event', '행사 안내'], ['shop', '쇼핑몰 API'], ['docs', '도움말']].map(([id, name]) => ({ id, name, path: '~/projects/' + id, createdAt: demo.at(0) })),
    sessions: list, activeWorkspaceId: 'event', activeSessionId: active,
  }
  const model = shell(list, active, scene.layout, bots(scene.bot ?? 0), scene.bot === 2 ? { botReportsUnread: 1 } : {})
  const loops = [demo.loop(scene.loop ?? 0)]
  return {
    answers: {
      getLocale: { preference: 'ko', language: 'ko' }, shellState: model, loopList: { enabled: true, loops }, remoteLoopList: { groups: [] }, reviewQueue: { items: [], count: 0 },
      loopRounds: demo.rounds(scene.loop ?? 0), botHome: demo.botHome(scene.bot ?? 0), notices: { notices: [] }, botProposals: { proposals: [] },
      botReports: { reports: scene.bot === 2 ? [{ ...demo.botReport, handle: '아침이', pane: 'bot', items: demo.botItems, read: false, repeat: 1, job: '아침 신청 정리' }] : [] },
    },
    messages: [{ kind: 'snapshot', snapshot }, { kind: 'shell', shell: model }, { kind: 'loops', enabled: true, loops }, ...projected.map((p) => p.mighty).filter(Boolean),
      ...list.map((s) => composer(s, s.draft)), ...list.map((s) => ({ kind: 'cards', paneId: s.id, cards: [] }))],
  }
}

const require = createRequire(join(repo, 'web/package.json'))
const { chromium } = require('playwright')
const { createServer } = await import(createRequire(join(page, 'package.json')).resolve('vite').replace(/index\.cjs$/, 'dist/node/index.js'))

const wanted = process.argv.slice(2)
const picked = ([name]) => !wanted.length || wanted.some((w) => name.startsWith(w))
const away = Object.entries(remote).filter(picked)
const chosen = Object.entries(scenes).filter(picked)
const flat = [...chosen.flatMap(([, scene]) => scene.panes), ...away.map(([, scene]) => demo.lead(scene.now))]
const projected = demo.project(flat, join(repo, 'native/tauri'))
let next = 0
const states = chosen.map(([name, scene]) => ({ name, scene, state: messages(scene, scene.panes.map(() => projected[next++])) }))
const visits = away.map(([name, scene]) => ({ name, scene, film: replies(scene, projected[next++]) }))

const serve = async (root, config, cache, plugins = []) => {
  const server = await createServer({ root, configFile: join(root, config), logLevel: 'error', cacheDir: join(tmpdir(), cache), plugins, server: { port: 0, strictPort: false, host: '127.0.0.1', hmr: false, fs: { allow: [repo] } } })
  await server.listen()
  return { server, url: server.resolvedUrls.local[0] }
}
/** The web client's own server with one more page: remote.tsx. */
const stage = {
  name: 'film-stage',
  configureServer(server) {
    server.middlewares.use('/film.html', async (_request, response) => {
      const html = `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="color-scheme" content="light dark"></head><body><div id="root"></div><script type="module" src="/@fs${join(here, 'remote.tsx')}"></script></body></html>`
      response.setHeader('content-type', 'text/html')
      response.end(await server.transformIndexHtml('/film.html', html))
    })
  },
}
const desktop = states.length && (await serve(page, 'vite.config.ts', 'mighty-film-vite'))
const web = visits.length && (await serve(join(repo, 'web'), 'vite.config.mts', 'mighty-film-web', [stage]))
const browser = await chromium.launch({ executablePath: chrome, headless: true })

/** One picture in a context of its own: the fake clock belongs to the context. */
async function shoot({ name, scene }, size, scale, enter) {
  const context = await browser.newContext({ viewport: size, deviceScaleFactor: scale, locale: 'ko-KR', timezoneId: 'Asia/Seoul', colorScheme: 'dark', reducedMotion: 'reduce' })
  const tab = await context.newPage()
  tab.setDefaultTimeout(10_000)
  tab.on('pageerror', (error) => { console.error(name, String(error)); process.exitCode = 1 })
  await tab.clock.install({ time: scene.at ?? demo.at(scene.now) })
  await enter(tab)
  await tab.clock.runFor(1500)
  await tab.evaluate(() => document.fonts.ready)
  await tab.waitForTimeout(250)
  await tab.screenshot({ path: join(shots, name + '.png') })
  await context.close()
  console.log(name)
}
const enterDesktop = ({ scene, state }) => async (tab) => {
  await tab.addInitScript(readFileSync(join(here, 'host.js'), 'utf8'))
  await tab.addInitScript((given) => window.film.start(given), state)
  await tab.goto(desktop.url)
  await tab.waitForSelector(scene.map ? '[data-testid="mighty-diagram"]' : '.sidebar-tabs-track')
  // At this size the zoom's "100%" folds onto a second line with the headless browser's font; the app shows one line.
  await tab.addStyleTag({ content: '.mighty-zoom-label { white-space: nowrap; }' })
  const go = async (event, detail) => { await tab.evaluate(([e, d]) => window.dispatchEvent(new CustomEvent(e, { detail: d })), [event, detail]); await tab.clock.runFor(400) }
  await tab.clock.runFor(1500)
  if (scene.loop !== undefined) { await go('mighty:sidebar-tab', 'loops'); await tab.getByText('신청 화면을 휴대폰에 맞추기').first().click() }
  if (scene.bot !== undefined) { await go('mighty:sidebar-tab', 'bots'); await go('mighty:open-bot-home', 'bot'); if (scene.bot === 2) await go('mighty:open-report-box', { tab: 'bots' }) }
  if (scene.map) await tab.locator('[data-testid^="mighty-log-toggle"]').click()
  for (let i = 0; i < (scene.out ?? 0); i++) { await tab.getByLabel('축소').last().click(); await tab.clock.runFor(300) }
  if (scene.map || scene.ouro) await frame(tab, scene)
}
/** Moves the diagram as a wheel would, so the first block stands at the top (map) or the execution's card is in view (ouro). */
async function frame(tab, scene) {
  if (scene.ouro) { await tab.locator('.mighty-execution').first().locator('xpath=ancestor::*[contains(@class,"mighty-node") or contains(@class,"mighty-block")][1]').getByRole('button').first().click(); await tab.clock.runFor(400) }
  const target = scene.ouro ? tab.locator('.mighty-execution') : tab.getByText('요청 1 ·')
  const box = await target.first().boundingBox().catch(() => null)
  if (!box) return console.error('no block to frame')
  await tab.mouse.move(700, 420)
  await tab.mouse.wheel(scene.ouro ? box.x - 800 : 0, scene.ouro ? 0 : box.y - 150)
  await tab.mouse.move(2, 2)
  await tab.clock.runFor(400)
}
const enterWeb = ({ scene, film }) => async (tab) => {
  await tab.addInitScript((given) => { window.film = given }, film)
  await tab.goto(web.url + 'film.html')
  await tab.waitForSelector('[data-testid="sidebar"], .detail', { state: 'attached' })
  await tab.clock.runFor(1500)
  if (scene.route.section !== 'workspaces') return
  await tab.waitForSelector('[data-testid="mighty-diagram"]')
  for (let i = 0; i < (scene.out ?? 0); i++) { await tab.getByLabel('축소').last().click(); await tab.clock.runFor(300) }
}

try {
  // The first visit makes the servers read and transform the sources; the pictures after it only draw.
  await Promise.all([desktop && desktop.url, web && web.url + 'film.html'].filter(Boolean).map(async (url) => { const tab = await browser.newPage(); await tab.addInitScript((given) => { window.film = given }, visits[0]?.film); await tab.goto(url); await tab.waitForTimeout(3000); await tab.close() }))
  const queue = [...states.map((item) => () => shoot(item, item.scene.size ?? { width: 1280, height: 720 }, 3, enterDesktop(item))), ...visits.map((item) => () => shoot(item, item.scene.size, 3, enterWeb(item)))]
  const work = async () => { for (let job; (job = queue.shift()); ) await job() }
  await Promise.all([work(), work(), work(), work()])
} finally {
  await browser.close()
  await Promise.all([desktop, web].filter(Boolean).map((each) => each.server.close()))
}

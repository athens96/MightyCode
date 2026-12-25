// The film's made-up project and every state its screens show. All names, files and people here are fictional.
import { execFileSync } from 'node:child_process'

const start = Date.parse('2026-12-26T10:00:00+09:00')
/** Seconds into the demo morning, as the app stores a time. */
export const at = (seconds) => new Date(start + seconds * 1000).toISOString()

const settings = { effort: 'default', permissionMode: 'auto', maxTurns: null, maxBudgetUsd: null }
const usage = (n) => ({ inputTokens: n, outputTokens: Math.round(n / 9), cacheReadTokens: n * 4, cacheCreationTokens: 0 })

const pane = (id, workspaceId, title, provider, status, rest = {}) => ({
  id, workspaceId, title, kind: 'claude', provider, status, model: 'default', createdAt: at(0), draft: '', logs: [], settings,
  graphSizesLayout: 1, ...rest,
})

let serial = 0
const tool = (seconds, kind, toolName, summary, state = 'completed', output) => ({
  id: 'e' + ++serial, kind: 'output', text: '', timestamp: at(seconds),
  activity: { id: 'a' + serial, provider: 'claude', kind, state, toolName, summary, ...(output ? { output } : {}) },
})
const says = (seconds, text) => ({ id: 'e' + ++serial, kind: 'assistant', text, timestamp: at(seconds) })

const agent = (id, type, title, began, ended, now, entries, answer) => {
  if (now < began) return []
  const done = now >= ended
  return [{
    id, title, input: title, status: done ? 'completed' : 'running', identity: { type },
    figures: { startedAt: at(began), ...(done ? { endedAt: at(ended) } : {}), toolCalls: entries.length },
    usage: usage(done ? 21000 : 9000),
    entries: [...entries.filter((e) => Date.parse(e.timestamp) <= start + now * 1000), ...(done ? [says(ended, answer)] : [])],
  }]
}

export const REQUEST = '행사 안내 페이지를 만들어 줘. 일정, 오시는 길, 참가 신청이 필요해.'

const plan = [
  ['요구 사항 정리', 0, 40],
  ['화면 디자인', 40, 110],
  ['일정과 신청 폼 구현', 110, 260],
  ['신청 흐름 테스트', 260, 340],
  ['코드 검토', 340, 400],
  ['마무리와 결과 정리', 400, 430],
]
export const planned = plan.length

const ANSWER = `행사 안내 페이지를 완성했습니다.

- **일정**: 시간표를 카드로 보여 주고 휴대폰에서도 읽기 쉽게 했습니다.
- **오시는 길**: 지도와 교통편을 한곳에 모았습니다.
- **참가 신청**: 이름과 연락처를 확인한 뒤 접수합니다.

테스트 18개를 모두 통과했습니다.`

/** The lead's pane `now` seconds into its request. */
export function lead(now) {
  serial = 0
  const done = now >= 430
  const root = [
    says(6, '먼저 있는 자료를 살펴보고 일을 나누겠습니다.'),
    tool(14, 'read', 'Read', 'content/schedule.json'),
    tool(120, 'edit', 'Edit', 'src/pages/Event.tsx'),
    tool(300, 'command', 'Bash', 'npm test'),
    tool(410, 'edit', 'Edit', 'README.md'),
  ].filter((e) => Date.parse(e.timestamp) <= start + now * 1000)
  const agents = [
    ...agent('explore', 'Explore', '있는 자료 살펴보기', 8, 38, now, [tool(12, 'read', 'Read', 'content/schedule.json'), tool(24, 'read', 'Read', 'src/App.tsx')], '일정 자료와 쓰던 화면 틀을 찾았습니다.'),
    ...agent('designer', 'designer', '첫 화면과 색 정하기', 44, 105, now, [tool(50, 'edit', 'Write', 'src/styles/event.css'), tool(80, 'edit', 'Edit', 'src/pages/Event.tsx')], '첫 화면과 색을 정했습니다.'),
    ...agent('schedule', 'executor', '일정과 오시는 길 만들기', 114, 215, now, [tool(118, 'edit', 'Write', 'src/components/Schedule.tsx'), tool(170, 'edit', 'Write', 'src/components/Map.tsx')], '일정과 오시는 길을 만들었습니다.'),
    ...agent('form', 'executor', '참가 신청 폼 만들기', 116, 250, now, [tool(122, 'edit', 'Write', 'src/components/SignupForm.tsx'), tool(190, 'edit', 'Edit', 'src/api/signup.ts')], '신청 폼과 확인 절차를 만들었습니다.'),
    ...agent('tests', 'test-engineer', '신청 흐름 테스트하기', 264, 335, now, [tool(270, 'edit', 'Write', 'src/api/signup.test.ts'), tool(310, 'command', 'Bash', 'npm test')], '테스트 18개를 모두 통과했습니다.'),
    ...agent('review', 'code-reviewer', '코드 검토하기', 344, 395, now, [tool(350, 'read', 'Read', 'src/components/SignupForm.tsx')], '고칠 곳이 없습니다.'),
  ]
  const steps = plan.map(([content, from, to], i) => ({
    key: 's' + i, content, activeForm: content,
    status: now >= to ? 'completed' : now >= from + 3 ? 'in_progress' : 'pending',
    ...(now >= from + 3 ? { startedAt: at(from + 3) } : {}), ...(now >= to ? { endedAt: at(to) } : {}),
  }))
  const run = {
    id: 'r1', input: REQUEST, status: done ? 'completed' : 'running', provider: 'claude', rootEntries: root, agents,
    ...(now >= 3 ? { steps } : {}), usage: usage(46000),
    resultEntries: done ? [{ id: 'r1-answer', kind: 'assistant', text: ANSWER, timestamp: at(430) }] : [],
    ...(done ? { finalOutput: ANSWER } : {}),
  }
  return pane('lead', 'event', '행사 안내 페이지', 'claude', done ? 'completed' : 'running', { graphRuns: [run] })
}

/** Another agent's pane with one request. */
function helper(id, title, provider, input, rows, answer, ends, now) {
  const done = now >= ends
  const run = {
    id: id + '-r', input, status: done ? 'completed' : 'running', provider,
    rootEntries: rows.filter((e) => Date.parse(e.timestamp) <= start + now * 1000).map((e) => ({ ...e, provider, activity: e.activity && { ...e.activity, provider } })),
    agents: [], resultEntries: done ? [{ id: id + '-a', kind: 'assistant', text: answer, timestamp: at(ends), provider }] : [],
    ...(done ? { finalOutput: answer } : {}),
  }
  return pane(id, 'event', title, provider, done ? 'completed' : 'running', { graphRuns: [run] })
}
export const codex = (now) => helper('codex', '신청 API', 'codex', '참가 신청을 저장하는 API를 만들어 줘.',
  [says(9, '저장할 항목과 오류 응답부터 정하겠습니다.'), tool(20, 'edit', 'Edit', 'server/signup.ts'), tool(60, 'command', 'Bash', 'npm test')],
  '신청을 저장하는 API를 만들었습니다. 같은 연락처로 두 번 신청하면 알려 줍니다.', 150, now)
export const gemini = (now) => helper('gemini', '영어 번역', 'gemini', '안내 문구를 영어로도 준비해 줘.',
  [says(8, '안내 문구를 모아 영어로 옮기겠습니다.'), tool(30, 'edit', 'Edit', 'content/en.json')],
  '안내 문구 42개를 영어로 옮겼습니다.', 90, now)

const KEY = 'exec_event_page'
const criteria = ['일정이 시간 순서로 보인다', '오시는 길에 지도가 나온다', '빈칸이 있으면 신청을 막는다', '신청하면 확인 문구가 나온다', '휴대폰 화면에서 잘리지 않는다', '모든 테스트를 통과한다']
/** The Ouroboros pane with `ok` of its acceptance criteria met. */
export function ouroboros(ok) {
  serial = 900
  const all = ok >= criteria.length
  const goal = '일정, 오시는 길, 참가 신청이 있는 행사 안내 페이지'
  const run = {
    id: 'o1', input: '/ouroboros:auto 행사 안내 페이지를 만들고 완료 조건까지 확인해 줘', status: 'completed', provider: 'claude',
    rootEntries: [{ ...tool(20, 'tool', 'mcp__plugin_ouroboros_ouroboros__ouroboros_start_auto', 'ouroboros_start_auto'), activity: {
      id: 'ouro', provider: 'claude', kind: 'tool', state: 'completed', toolName: 'mcp__plugin_ouroboros_ouroboros__ouroboros_start_auto', summary: 'ouroboros_start_auto', output: `Execution ID: ${KEY}` } }],
    agents: [], usage: usage(12000),
    resultEntries: [{ id: 'o1-a', kind: 'assistant', text: `완료 조건 ${criteria.length}개를 정하고 실행을 시작했습니다. 조건마다 확인하며 진행합니다.`, timestamp: at(30) }],
    finalOutput: '.',
  }
  run.finalOutput = run.resultEntries[0].text
  const running = all ? 0 : 1
  return {
    session: pane('ouro', 'event', 'Ouroboros 실행', 'claude', 'completed', { graphRuns: [run] }),
    open: [`2:o1:ouroboros-execution:${KEY}`],
    cards: { [KEY]: {
      status: all ? 'completed' : 'running', statusWord: all ? '완료' : '실행 중', goal, progress: `AC ${ok}/${criteria.length} 완료`, done: ok / criteria.length,
      counts: all ? [`완료 ${ok}`] : [`완료 ${ok}`, `실행 ${running}`, `대기 ${criteria.length - ok - running}`],
      footer: `실행 ${KEY}`, key: KEY, listOpen: true, opening: false, openFailed: false,
      acs: criteria.map((title, i) => ({ title, depth: 0, status: i < ok ? 'completed' : i === ok ? 'executing' : 'pending', statusWord: i < ok ? '완료' : i === ok ? '실행 중' : '대기' })),
    } },
  }
}

// ── loops ──
const checks = [
  { id: 'types', text: '타입 검사를 통과한다', check: { kind: 'verifyConfig', name: 'typecheck', command: 'npm run typecheck', cwd: null }, level: 'L1' },
  { id: 'unit', text: '모든 테스트를 통과한다', check: { kind: 'verifyConfig', name: 'test', command: 'npm test', cwd: null }, level: 'L2' },
  { id: 'phone', text: '휴대폰 화면에서 잘리지 않는다', check: { kind: 'command', name: 'phone', command: 'npm run test:phone', cwd: null }, level: 'L3' },
]
const results = [
  { types: '오류 0개', unit: '16개 통과, 2개 실패', phone: '신청 단추가 화면 밖에 있음' },
  { types: '오류 0개', unit: '18개 통과', phone: '신청 단추가 화면 밖에 있음' },
  { types: '오류 0개', unit: '18개 통과', phone: '5개 화면 크기 통과' },
]
const failed = [['unit', 'phone'], ['phone'], []]
const span = [[0, 240], [240, 420], [420, 560]]
/** The loop `now` seconds after it began. */
export function loop(now) {
  const turns = span.flatMap(([from, to], i) => now < from ? [] : [{
    n: i + 1, kind: i ? 'repair' : 'build', runId: 'turn-' + (i + 1), startedAt: at(from), finishedAt: now >= to ? at(to) : null,
    outcome: now < to ? 'running' : failed[i].length ? 'failed' : 'passed', failed: now < to ? [] : failed[i],
    changedFiles: now < to ? 0 : [9, 3, 2][i], added: now < to ? 0 : [312, 41, 18][i], removed: now < to ? 0 : [8, 12, 6][i], costUsd: 0.4,
  }])
  const last = span.findLastIndex(([, to]) => now >= to)
  const live = turns.find((t) => t.outcome === 'running')
  const passed = last === 2
  const judged = now >= 600
  return {
    id: 'loop', paneId: 'loopbot', workspaceId: 'event', title: '신청 화면을 휴대폰에 맞추기', goal: '참가 신청 화면을 휴대폰에서도 잘리지 않게 하고, 모든 테스트를 통과시켜 줘.',
    state: judged ? 'passed' : 'running', phase: judged ? 'done' : passed ? 'judge' : live?.kind === 'repair' ? 'repair' : 'build', bot: '토리', judge: 'codex',
    criteria: checks.map((c) => ({ ...c, status: last < 0 ? 'pending' : failed[last].includes(c.id) ? 'failed' : 'passed', evidence: last < 0 ? null : { level: c.level, summary: results[last][c.id], at: at(span[last][1]), durationMs: 2400 } })),
    criteriaHash: 'demo', limits: { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 }, iterations: turns,
    guard: { protectedFiles: 12, touched: [], testsAtStart: 16, testsNow: 18, skipsAdded: 0, flags: [] },
    judgements: judged ? [{ at: at(600), verdict: 'met', reason: '다섯 가지 화면 크기에서 신청 단추가 보이고, 테스트가 모두 통과합니다.', agent: 'codex', costUsd: 0.05 }] : [],
    costUsd: 1.2, startedAt: at(0), finishedAt: judged ? at(600) : null, stopReason: judged ? 'passed' : null, baseCommit: 'a91c2e0f1234',
    activeMinutes: now / 60, activeAt: at(now),
    progress: judged ? null : passed ? { step: 'judge', since: at(560), agent: 'codex' } : { step: live.kind, since: live.startedAt, agent: 'claude' },
  }
}
const did = [
  { asked: '참가 신청 화면을 휴대폰에 맞춰 줘.', plan: ['신청 화면 구조 살펴보기', '좁은 화면 배치 만들기', '테스트 실행'], answer: '좁은 화면 배치를 만들었습니다.', files: ['src/components/SignupForm.tsx', 'src/styles/event.css'] },
  { asked: '실패한 완료 조건을 고쳐 줘.', plan: ['실패한 테스트 원인 찾기', '연락처 확인 고치기', '테스트 다시 실행'], answer: '연락처 확인을 고쳐 테스트를 통과했습니다.', files: ['src/api/signup.ts'] },
  { asked: '실패한 완료 조건을 고쳐 줘.', plan: ['신청 단추 위치 고치기', '화면 크기 다섯 가지로 확인'], answer: '신청 단추가 모든 화면 크기에서 보입니다.', files: ['src/styles/event.css'] },
]
export function rounds(now) {
  const record = loop(now)
  return { live: null, rounds: Object.fromEntries(record.iterations.map((turn, i) => {
    const over = turn.outcome !== 'running'
    return [turn.runId, {
      runId: turn.runId, asked: did[i].asked, said: [], uses: { read: 6, edit: 4, command: 3 }, helpers: [], live: !over, more: 0,
      plan: did[i].plan.map((text, n) => ({ text, status: over ? 'completed' : n === 0 ? 'completed' : n === 1 ? 'in_progress' : 'pending', files: over ? 1 : 0 })),
      answer: over ? did[i].answer : '', files: over ? did[i].files.map((path) => ({ path, status: 'M', added: 14, removed: 5 })) : [],
      checks: over ? checks.map((c) => ({ id: c.id, passed: !failed[i].includes(c.id), summary: results[i][c.id], durationMs: 2100 })) : [],
    }]
  })) }
}

// ── bots ──
const morning = Date.parse('2026-12-28T09:00:00+09:00')
const report = '새 신청 12건, 문의 3건입니다. 주차 문의가 가장 많습니다.'
export function botHome(stage) {
  const run = (id, name, days, reason) => ({ id, name, state: 'done', word: '완료', reason, at: new Date(morning - days * 864e5).toISOString(), pane: 'bot', times: 1 })
  return {
    pane: 'bot', handle: '아침이', title: '아침 정리 봇', agent: 'claude', workspace: '행사 안내', permission: '자동', wide: false, asleep: false, muted: false, paused: false,
    spent: null, budget: null, approvals: [],
    jobs: [
      { key: 'morning', name: '아침 신청 정리', kind: '예약', schedule: true, what: '0 9 * * 1-5', next: new Date(morning + (stage ? 864e5 : 0)).toISOString(), enabled: true, own: true, runnable: true },
      { key: 'weekly', name: '주간 문의 모음', kind: '예약', schedule: true, what: '0 17 * * 5', next: '2027-01-01T08:00:00.000Z', enabled: true, own: true, runnable: true },
    ],
    runs: [...(stage === 1 ? [{ ...run('now', '아침 신청 정리', 0, '예약'), state: 'running', word: '실행 중', job: 'morning' }] : stage ? [{ ...run('now', '아침 신청 정리', 0, '예약'), job: 'morning' }] : []),
      { ...run('b', '주간 문의 모음', 3, '예약'), job: 'weekly' }, { ...run('c', '아침 신청 정리', 3, '예약'), job: 'morning' }],
    metrics: [], onboarding: null, once: [],
  }
}
export const botReport = { id: 'rep', status: 'report', summary: report, at: new Date(morning + 60e3).toISOString(), unread: true }
export const botNow = (stage) => new Date(morning + [-120e3, 20e3, 90e3][stage]).toISOString()

/** The bot's pane: its scheduled request, and what it answered. */
export function botPane(stage) {
  serial = 1500
  const now = morning + 20e3
  const stamp = (e, seconds) => ({ ...e, timestamp: new Date(morning + seconds * 1000).toISOString() })
  const done = stage === 2
  const answer = `${report}\n\n- 새 신청 12건을 명단에 더했습니다.\n- 문의 3건에 답변 초안을 만들었습니다.\n- 주차 안내를 첫 화면에 넣는 것을 추천합니다.`
  const run = {
    id: 'b1', input: '밤사이 들어온 신청과 문의를 정리해서 보고해 줘.', status: done ? 'completed' : 'running', provider: 'claude', agents: [],
    rootEntries: [stamp(says(0, '밤사이 들어온 신청과 문의를 모으겠습니다.'), 4), stamp(tool(0, 'read', 'Read', 'data/signups.csv'), 9), stamp(tool(0, 'read', 'Read', 'data/questions.csv'), 14)],
    resultEntries: done ? [{ id: 'b1-a', kind: 'assistant', text: answer, timestamp: new Date(now + 40e3).toISOString() }] : [], ...(done ? { finalOutput: answer } : {}),
  }
  return pane('bot', 'event', '아침 정리 봇', 'claude', ['idle', 'running', 'completed'][stage], { graphRuns: stage ? [run] : [] })
}
export const botItems = [{ text: '새 신청 12건을 명단에 더했습니다' }, { text: '문의 3건에 답변 초안을 만들었습니다' }, { text: '주차 안내를 첫 화면에 넣는 것을 추천합니다' }]

/** The diagram's words for these panes, by the app's own projection (native/tauri/crates/mighty-graph/examples/film_projection.rs). */
export function project(panes, tauri) {
  const out = execFileSync('cargo', ['run', '-q', '-p', 'mighty-graph', '--example', 'film_projection'], {
    cwd: tauri, input: JSON.stringify(panes.map((p) => (p.session ? p : { session: p, cards: {} }))), maxBuffer: 1 << 28, encoding: 'utf8',
  })
  return JSON.parse(out)
}

// A Claude pane as GET /m1/sessions/:id/mighty sends it, typed by the desktop page's own records: a finished request whose
// two sub-agents reported back, and a running one with a sub-agent and a background command. The copy is the host's
// (Korean, as a Korean computer sends it); the node ids are the ones the desktop layout gives these runs in the role view.
import type { MightyGraphRun, RunSession } from '../../native/windows/web/src/store/models'
import type { MightyBlockCopy, MightyInputs, MightyPane, TimelineGroup } from '../../native/windows/web/src/mighty/types'

const at = (minute: number, second = 0) => `2026-12-20T09:${String(minute).padStart(2, '0')}:${String(second).padStart(2, '0')}Z`
const ms = (minute: number, second = 0) => Date.parse(at(minute, second))

export const answer = [
  'The login error now names the field that failed.',
  '',
  '- Changed `src/login/Form.tsx:42`',
  '- See [the guide](https://example.com/guide) for the wording.',
  '- [Run this](javascript:void0) and [open this](file:///etc/passwd) stay inert.',
].join('\n')

const runs: MightyGraphRun[] = [
  {
    id: 'run-1',
    input: '로그인 화면의 오류 메시지를 고쳐 줘',
    status: 'completed',
    provider: 'claude',
    configuredModel: 'opus',
    rootEntries: [
      { id: 'r1-u', kind: 'user', text: '로그인 화면의 오류 메시지를 고쳐 줘', timestamp: at(0) },
      { id: 'r1-a', kind: 'assistant', text: 'I will look at the login form first.', timestamp: at(0, 5) },
    ],
    agents: [
      {
        id: 'a1',
        title: 'Find the login form',
        input: 'Find where the login error text is built',
        status: 'completed',
        entries: [{ id: 'a1-1', kind: 'assistant', text: 'Found it in `src/login/Form.tsx`.', timestamp: at(0, 20) }],
        identity: { type: 'Explore' },
        figures: { startedAt: at(0, 6), endedAt: at(0, 40), toolCalls: 5 },
      },
      {
        id: 'a2',
        title: 'Check the tests',
        input: 'Run the login tests',
        status: 'completed',
        entries: [{ id: 'a2-1', kind: 'assistant', text: 'All 12 tests pass.', timestamp: at(1, 20) }],
        identity: { type: 'general-purpose' },
        figures: { startedAt: at(0, 45), endedAt: at(1, 30), toolCalls: 3 },
      },
    ],
    resultEntries: [{ id: 'r1-res', kind: 'assistant', text: answer, timestamp: at(2) }],
    finalOutput: answer,
  },
  {
    id: 'run-2',
    input: 'Add a dark mode toggle',
    status: 'running',
    provider: 'claude',
    configuredModel: 'opus',
    rootEntries: [{ id: 'r2-u', kind: 'user', text: 'Add a dark mode toggle', timestamp: at(5) }],
    agents: [
      {
        id: 'b1',
        title: 'Write the toggle',
        input: 'Add the toggle component',
        status: 'running',
        entries: [{ id: 'b1-1', kind: 'assistant', text: 'Writing Toggle.tsx', timestamp: at(5, 30) }],
        identity: { type: 'general-purpose' },
        figures: { startedAt: at(5, 10), toolCalls: 2 },
      },
      {
        id: 't1',
        kind: 'task',
        title: 'npm run build',
        input: 'npm run build',
        status: 'running',
        entries: [],
        background: true,
        figures: { startedAt: at(5, 20) },
      },
    ],
    resultEntries: [],
  },
]

const base = (kind: string, title: string, status: string, tone: string): MightyBlockCopy => ({
  kind,
  title,
  state: '',
  help: '',
  indicator: tone === 'run' ? 'animating' : 'none',
  outline: tone === 'run' ? 'marching' : 'none',
  status,
  tone,
  fromRecord: false,
})
const role = (name: 'lead' | 'subagent' | 'task', ink: string, summary: string, type?: string) => ({
  name,
  ink,
  marks: [],
  summary,
  ...(type ? { type, typeChip: type } : {}),
})
const card = (title: string, identity: string, running: boolean, ink: string, start: number, end?: number) => ({
  title,
  identity,
  status: running ? 'running' : 'completed',
  stateWord: running ? '실행 중' : '완료',
  before: [],
  after: [],
  startedAt: start,
  ...(end ? { endedAt: end } : {}),
  running,
  nested: 0,
  marks: [],
  ink,
  summary: title + ' · ' + identity,
  isTask: identity === '명령',
  activateHelp: '눌러서 펼치기',
})

export const titles = {
  request1: '요청 1 · Claude',
  agent1: 'Find the login form',
  agent2: 'Check the tests',
  result1: '결과',
  request2: '요청 2 · Claude',
  agent3: 'Write the toggle',
  task: 'npm run build',
}

const blocks: Record<string, MightyBlockCopy> = {
  '5:run-1:request': { ...base('request', titles.request1, 'completed', 'done'), provider: 'claude', flow: { role: role('lead', 'taskText', 'Claude · Opus') } },
  '5:run-1:delegate:main': {
    ...base('delegate', '', 'completed', 'done'),
    flow: { line: { head: '위임', parts: [{ text: 'Explore 1', ink: 'agentText' }, { text: 'general-purpose 1', ink: 'agentText' }], text: '위임 · Explore 1 · general-purpose 1' } },
  },
  '5:run-1:agent:a1': { ...base('agent', titles.agent1, 'completed', 'done'), flow: { card: card(titles.agent1, 'Explore', false, 'agentText', ms(0, 6), ms(0, 40)), role: role('subagent', 'agentText', 'Explore', 'Explore') } },
  '5:run-1:agent:a2': { ...base('agent', titles.agent2, 'completed', 'done'), flow: { card: card(titles.agent2, 'general-purpose', false, 'agentText', ms(0, 45), ms(1, 30)), role: role('subagent', 'agentText', 'general-purpose', 'general-purpose') } },
  '5:run-1:result': { ...base('result', titles.result1, 'completed', 'done'), filesRunId: 'run-1' },
  '5:run-2:request': { ...base('request', titles.request2, 'running', 'run'), provider: 'claude', flow: { role: role('lead', 'taskText', 'Claude · Opus') } },
  '5:run-2:delegate:main': {
    ...base('delegate', '', 'running', 'run'),
    flow: { line: { head: '위임', parts: [{ text: 'general-purpose 1', ink: 'agentText' }, { text: '명령 1', ink: 'ink2' }], text: '위임 · general-purpose 1 · 명령 1' } },
  },
  '5:run-2:agent:b1': { ...base('agent', titles.agent3, 'running', 'run'), flow: { card: card(titles.agent3, 'general-purpose', true, 'agentText', ms(5, 10)), role: role('subagent', 'agentText', 'general-purpose', 'general-purpose') } },
  '5:run-2:agent:t1': {
    ...base('agent', titles.task, 'running', 'run'),
    background: true,
    outputTail: ['vite v8.4.4 building for production...', 'transforming...'],
    flow: { card: card(titles.task, '명령', true, 'ink2', ms(5, 20)), role: role('task', 'ink2', '명령') },
  },
  '5:run-2:execution': { ...base('work', '실행', 'running', 'run'), flow: { card: { ...card('실행', 'Claude', true, 'taskText', ms(5)), prose: true, activity: 'Writing Toggle.tsx' } } },
}

const inputs: MightyInputs = {
  planRecords: [],
  galleries: [],
  executions: [],
  files: { 'run-1': [{ path: 'src/login/Form.tsx', line: 42 }] },
  older: 0,
  retainedStart: 0,
  summary: '요청 2 · 에이전트 3',
  summaryHelp: '이 창의 요청과 에이전트',
  executionCards: {},
  animations: true,
  header: 'Mighty',
  fanOut: true,
  log: {
    status: [{ text: '실행 중', ink: 'accent' }],
    statusText: '실행 중 · 에이전트 1 · 명령 1',
    rows: [
      { id: 'l1', clock: '09:05', who: 'Claude', ink: 'taskText', what: 'Write the toggle 위임', nodeId: '5:run-2:agent:b1' },
      { id: 'l2', clock: '09:05', who: '명령', ink: 'ink2', what: 'npm run build', nodeId: '5:run-2:agent:t1' },
    ],
    collapsed: false,
  },
  progress: {
    'run-2': {
      title: '진행 상황',
      heading: '요청 2',
      request: 'Add a dark mode toggle',
      stateWord: '실행 중',
      status: 'running',
      count: '1/3',
      rows: [
        { index: 0, text: 'Find the theme settings', state: 'done', startedAt: ms(5), endedAt: ms(5, 9) },
        { index: 1, text: 'Write the toggle', state: 'current', nodeId: '5:run-2:agent:b1', startedAt: ms(5, 10) },
        { index: 2, text: 'Check the build', state: 'pending' },
      ],
      hidden: 0,
      running: true,
      requestNodeId: '5:run-2:request',
      requestHelp: '요청으로 이동',
      background: [{ id: '5:run-2:agent:t1', text: 'npm run build', agent: false, state: 'current', startedAt: ms(5, 20) }],
    },
  },
}

const timeline: TimelineGroup[] = [
  {
    runId: 'run-1', ordinal: 1, title: titles.request1, status: 'completed', statusWord: '완료', tone: 'done', input: runs[0]!.input,
    tally: '2/2', open: false, older: false, rows: [], resultNodeId: '5:run-1:result', resultTone: 'done', result: answer, resultFolds: false,
  },
  {
    runId: 'run-2', ordinal: 2, title: titles.request2, status: 'running', statusWord: '실행 중', tone: 'run', input: runs[1]!.input,
    tally: '0/2', open: true, older: false, resultFolds: false,
    rows: [
      { nodeId: '5:run-2:agent:b1', kind: 'agent', kindLabel: '에이전트', title: titles.agent3, status: 'running', statusWord: '실행 중', tone: 'run', ring: true, ink: 'agentText' },
      { nodeId: '5:run-2:agent:t1', kind: 'agent', kindLabel: '명령', title: titles.task, status: 'running', statusWord: '실행 중', tone: 'run', ring: true, ink: 'ink2' },
    ],
  },
]

const session = {
  id: 'pane-1',
  workspaceId: 'w1',
  title: '로그인 오류 메시지',
  kind: 'claude',
  status: 'running',
  model: 'opus',
  provider: 'claude',
  createdAt: at(0),
  draft: '',
  logs: [],
  graphRuns: runs,
  graphViewMode: 'diagram',
} satisfies Partial<RunSession>

const mighty = { blocks, inputs, older: [], timeline } satisfies MightyPane

/** The reply as the host sends it (JSON). */
export const flowReply = { protocol: 1, revision: 7, session, mighty, trimmed: 0 }

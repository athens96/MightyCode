// The page's host while filming, put into the real desktop page before it starts (capture.mjs). It answers the page's calls from the state
// the film set last, and pushes the next one when asked. Nothing leaves the page.
(() => {
  const listeners = []
  let answers = {}
  let first = []
  const send = (data) => setTimeout(() => listeners.forEach((listener) => listener({ data })), 0)
  window.chrome = { webview: {
    addEventListener: (_type, listener) => listeners.push(listener),
    postMessage({ id, method, args }) {
      const answer = answers[method]
      const value = method === 'loopRounds' ? answer : answer && answer.byPane ? answer.byPane[args?.paneId] ?? null : answer ?? null
      send({ kind: 'result', id, ok: true, value })
      if (method === 'ready') first.forEach(send)
    },
  } }
  window.film = {
    start(state) { answers = state.answers; first = state.messages },
    show(state) { answers = state.answers; state.messages.forEach(send) },
  }
  localStorage.setItem('mc.theme', 'dark')
})()

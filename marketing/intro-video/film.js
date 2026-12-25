// The film as a function of time: seek(seconds) draws one frame. film.mjs photographs every frame; opened in a browser, the page plays.
// Edit the words, timings and camera moves here. A shot is a picture from out/shots; a camera is [second, x, y, width] in the app's own pixels.
const SITE = '' // An address for the last scene, when there is one to announce.

const scenes = [
  { length: 4.5, center: { title: 'Mighty Code', line: '여러 AI 에이전트를, 한 화면에서' } },
  {
    length: 15.5, number: 1, title: '여러 에이전트와 함께 개발',
    lines: [[0, '할 일을 말로 적으면 시작됩니다'], [4.2, 'Claude, Codex, Antigravity가 동시에 나눠서 일합니다'], [9.8, 'Ouroboros로 완료 기준을 하나씩 채워 갑니다']],
    clips: [
      { at: 0, shots: [0, 1, 2, 3, 4, 5, 6, 7, 8].map((i) => [0.5 + i * 0.3, 'type-' + i]), fade: 0.05, camera: [[0, 245, 371, 620], [3.4, 245, 371, 620], [4.4, 0, 0, 1280]] },
      { at: 4.2, shots: [[4.2, 'team-10'], [5.2, 'team-30'], [6.3, 'team-70'], [7.4, 'team-118'], [8.5, 'team-160']], camera: [[4.2, 0, 0, 1280], [5.4, 0, 0, 1280], [7.4, 252, 0, 1028]] },
      { at: 9.8, shots: [0, 1, 2, 3, 4, 5, 6].map((i) => [9.8 + i * 0.7, 'ouro-' + i]), camera: [[9.8, 252, 60, 1028], [11.6, 420, 150, 640]] },
    ],
  },
  {
    length: 11.5, number: 2, title: '일하는 과정을 다이어그램으로',
    lines: [[0, '누가 무엇을 맡았는지 그림으로 이어집니다'], [6, '요청부터 최종 결과까지 한눈에 봅니다']],
    clips: [
      { at: 0, shots: [[0, 'flow-5'], [1, 'flow-30'], [2, 'flow-60'], [3, 'flow-125'], [4, 'flow-200'], [5, 'flow-290']], camera: [[0, 252, 60, 1028], [1.8, 570, 138, 540]] },
      { at: 6, tall: true, shots: [[6, 'map-432']], camera: [[6, 300, 150, 800], [7, 300, 150, 800], [9.8, 105, 725, 1070]] },
    ],
  },
  {
    length: 8.5, number: 3, title: '진행 상황을 바로 확인',
    lines: [[0, '지금 하는 일과 걸린 시간이 단계별로 보입니다']],
    clips: [
      { at: 0, shots: [[0, 'flow-30'], [1.4, 'flow-60'], [2.4, 'flow-125'], [3.4, 'flow-255'], [4.4, 'flow-290'], [5.4, 'flow-360'], [6.2, 'flow-405'], [7, 'flow-432']], fade: 0.15, camera: [[0, 0, 0, 1280], [0.8, 0, 0, 1280], [2.2, 256, 138, 500]] },
    ],
  },
  {
    length: 12, number: 4, title: '검사하고 고치기를 반복하는 루프',
    lines: [[0, '목표와 완료 기준을 정해 맡깁니다'], [3, '검사에 실패하면 스스로 다시 고칩니다'], [8, '모두 통과하면 최종 리포트로 알려 줍니다']],
    clips: [
      { at: 0, shots: [[0, 'loop-60'], [2.6, 'loop-245'], [4.4, 'loop-300'], [5.6, 'loop-425'], [6.8, 'loop-570']], camera: [[0, 252, 0, 1028], [2.4, 252, 0, 1028], [3.6, 262, 362, 560]] },
      { at: 8, shots: [[8, 'loop-610']], camera: [[8, 262, 10, 760], [9.4, 262, 10, 760], [11.6, 252, 0, 1028]] },
    ],
  },
  {
    length: 11.5, number: 5, title: '휴대폰과 웹에서 이어서', remote: true,
    lines: [[0, '자리를 비워도 휴대폰에서 바로 승인합니다'], [5, '컴퓨터에서 하던 작업을 브라우저로 그대로 봅니다']],
    phone: [[0, 'phone-list'], [1.6, 'phone-ask'], [4.4, 'phone-flow-290'], [7, 'phone-flow-360'], [9, 'phone-flow-432']],
    web: [[0, 'web-flow-290'], [7, 'web-flow-360'], [9, 'web-flow-432']],
  },
  {
    length: 9, number: 6, title: '간단한 봇',
    lines: [[0, '정한 시간이 되면 알아서 일을 시작합니다'], [4.4, '끝나면 결과를 모아 보고합니다']],
    clips: [
      { at: 0, shots: [[0, 'bot-0'], [3, 'bot-1']], camera: [[0, 252, 0, 1028], [1.2, 700, 0, 580], [2.6, 700, 0, 580], [3.4, 0, 0, 1280]] },
      { at: 4.4, shots: [[4.4, 'bot-2']], camera: [[4.4, 252, 40, 1028], [5.4, 252, 40, 1028], [6.8, 780, 128, 500]] },
    ],
  },
  { length: 6, center: { title: 'Mighty Code', line: 'Mac과 Windows에서 시작하세요', topics: true, note: SITE || '예시 데이터를 넣은 실제 앱 화면으로 만들었습니다' } },
]

const add = (parent, tag, className = '', text = '') => { const el = parent.appendChild(document.createElement(tag)); el.className = className; el.textContent = text; return el }
const clamp = (v) => Math.min(1, Math.max(0, v))
const ease = (v) => { const x = clamp(v); return x * x * (3 - 2 * x) }
const FADE = 0.35

/** Pictures on top of each other: each one fades in over the one before. */
function stack(parent, shots, w, h, fade = 0.3) {
  const images = shots.map(([, name]) => { const img = add(parent, 'img'); img.src = `out/shots/${name}.png`; img.width = w; img.height = h; return img })
  return (t) => images.forEach((img, i) => {
    const after = shots[i + 1]
    img.style.opacity = i ? ease((t - shots[i][0]) / fade) : 1
    img.style.visibility = t >= (i ? shots[i][0] : -Infinity) && !(after && t > after[0] + fade) ? 'visible' : 'hidden'
  })
}
function cameraAt(keys, t) {
  const i = keys.findLastIndex((key) => key[0] <= t)
  if (i < 0) return keys[0].slice(1)
  const [from, to] = [keys[i], keys[i + 1] ?? keys[i]]
  const k = to === from ? 0 : ease((t - from[0]) / (to[0] - from[0]))
  return [1, 2, 3].map((n) => from[n] + (to[n] - from[n]) * k)
}

let start = 0
for (const scene of scenes) {
  const el = add(document.body, 'section', 'scene' + (scene.center ? ' center' : ''))
  const parts = []
  if (scene.center) {
    add(el, 'img').src = '../../site/assets/icon.png'
    add(el, 'h1', '', scene.center.title)
    add(el, 'p', '', scene.center.line)
    if (scene.center.topics) { const list = add(el, 'ul'); for (const topic of ['여러 에이전트', '다이어그램', '진행 상황', '루프', '휴대폰 · 웹', '봇']) add(list, 'li', '', topic) }
    if (scene.center.note) add(el, 'small', '', scene.center.note)
    parts.push((t) => { const k = scene.start ? ease(t / 0.9) : 1; el.style.transform = `translateY(${(1 - k) * 24}px)` })
  } else {
    const caption = add(el, 'div', 'caption')
    const h2 = add(caption, 'h2'); add(h2, 'b', '', String(scene.number)); h2.append(scene.title)
    const lines = scene.lines.map(([, text]) => add(caption, 'p', '', text))
    parts.push((t) => lines.forEach((line, i) => {
      const at = scene.lines[i][0], end = scene.lines[i + 1]?.[0] ?? Infinity
      line.style.opacity = i ? ease((t - at) / FADE) : 1
      if (t > end - FADE) line.style.opacity = 1 - ease((t - end + FADE) / FADE)
    }))
  }
  if (scene.clips) {
    const frame = add(el, 'div', 'frame window')
    scene.clips.forEach((clip, i) => {
      const layer = add(frame, 'div', 'clip'), camera = add(layer, 'div', 'camera')
      const draw = stack(camera, clip.shots, 1280, clip.tall ? 1560 : 720, clip.fade)
      parts.push((t) => {
        layer.style.opacity = i ? ease((t - clip.at) / FADE) : 1
        layer.style.visibility = i && t < clip.at ? 'hidden' : 'visible'
        const [x, y, w] = cameraAt(clip.camera, t), scale = 1520 / w
        camera.style.transform = `scale(${scale}) translate(${-x}px, ${-y}px)`
        draw(t)
      })
    })
  }
  if (scene.remote) {
    const browser = add(el, 'div', 'frame browser'), bar = add(browser, 'div', 'bar')
    for (let i = 0; i < 3; i++) add(bar, 'i')
    const web = stack(add(browser, 'div', 'view'), scene.web, 1240, 697.5)
    const phone = add(el, 'div', 'frame phone'), view = add(phone, 'div', 'camera')
    view.style.transform = `scale(${406 / 390})`
    const calls = stack(view, scene.phone, 390, 780)
    const tap = add(view, 'div', 'tap')
    parts.push((t) => {
      web(t); calls(t)
      const k = ease((t - 4.6) / 0.9)
      browser.style.opacity = k
      browser.style.transform = `translateX(${(1 - k) * -80}px)`
      phone.style.transform = `translateX(${(1 - k) * -595}px)`
      // The finger opens the waiting request, then allows it.
      const [x, y, at] = t < 1.8 ? [200, 215, 1.3] : [78, 541, 3.9]
      tap.style.left = x + 'px'; tap.style.top = y + 'px'
      tap.style.opacity = ease((t - at + 0.45) / 0.3) * (1 - ease((t - at - 0.15) / 0.3))
      tap.style.transform = `scale(${1.3 - 0.4 * ease((t - at + 0.35) / 0.35)})`
    })
  }
  Object.assign(scene, { el, parts, start })
  start += scene.length
}
window.duration = start
window.chapters = scenes.map((scene) => scene.start)

window.seek = (time) => {
  for (const { el, parts, start: from, length } of scenes) {
    const t = time - from
    el.hidden = t < 0 || t >= length
    el.style.display = el.hidden ? 'none' : ''
    if (el.hidden) continue
    el.style.opacity = Math.min(from ? ease(t / FADE) : 1, from + length === window.duration ? ease((length - t) / 0.8) : ease((length - t) / FADE))
    for (const part of parts) part(t)
  }
}
window.ready = Promise.all([document.fonts.load('700 60px Pretendard', '가'), document.fonts.load('500 34px Pretendard', '가'), ...[...document.images].map((img) => img.decode())])
if (!navigator.webdriver) window.ready.then(() => { const began = performance.now(); const tick = () => { window.seek(((performance.now() - began) / 1000) % window.duration); requestAnimationFrame(tick) }; tick() })

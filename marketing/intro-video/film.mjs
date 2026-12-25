// Makes the film: pictures of the app → frames → music → out/mighty-code-intro.mp4.
//   npm run film                  everything
//   npm run film -- --keep-shots  the pictures from last time
//   npm run film -- --stills      one picture a second, in out/stills, and no film
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { cpus } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { music } from './music.mjs'

const here = import.meta.dirname
const out = join(here, 'out')
const flag = (name) => process.argv.includes('--' + name)
const FPS = 30

async function run(command, args) {
  const [code] = await once(spawn(command, args, { stdio: 'inherit' }), 'exit')
  if (code) throw new Error(`${command} stopped with ${code}`)
}

if (!flag('keep-shots')) await run(process.execPath, [join(here, 'capture.mjs')])

const { chromium } = createRequire(join(here, '../../web/package.json'))('playwright')
const step = flag('stills') ? FPS : 1
const frames = join(out, flag('stills') ? 'stills' : 'frames')
rmSync(frames, { recursive: true, force: true })
mkdirSync(frames, { recursive: true })

const workers = Math.max(1, Math.min(6, Math.floor(cpus().length / 2)))
let seconds = 0
await Promise.all(Array.from({ length: workers }, async (_, worker) => {
  const browser = await chromium.launch({ executablePath: process.env.MIGHTY_CHROME_FOR_TESTING, headless: true })
  try {
    const page = await browser.newPage({ viewport: { width: 1920, height: 1080 } })
    page.on('pageerror', (error) => { console.error(String(error)); process.exitCode = 1 })
    await page.goto(pathToFileURL(join(here, 'film.html')).href)
    seconds = await page.evaluate(async () => { await window.ready; return window.duration })
    const total = Math.round(seconds * FPS)
    for (let i = worker * step; i < total; i += workers * step) {
      await page.evaluate((t) => window.seek(t), i / FPS)
      await page.screenshot({ path: join(frames, String(i / step).padStart(5, '0') + '.jpg'), type: 'jpeg', quality: 95 })
    }
  } finally {
    await browser.close()
  }
}))
if (process.exitCode) throw new Error('the film page had errors')
if (flag('stills')) process.exit(0)

const wav = join(out, 'music.wav'), film = join(out, 'mighty-code-intro.mp4')
writeFileSync(wav, music(seconds))
await run('ffmpeg', ['-v', 'error', '-y', '-framerate', String(FPS), '-i', join(frames, '%05d.jpg'), '-i', wav,
  '-vf', 'scale=out_color_matrix=bt709:out_range=tv,format=yuv420p', '-c:v', 'libx264', '-preset', 'medium', '-crf', '17', '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709',
  '-af', 'loudnorm=I=-20:TP=-2', '-ar', '48000', '-c:a', 'aac', '-b:a', '192k', '-movflags', '+faststart', '-shortest', film])
rmSync(frames, { recursive: true, force: true })
console.log(film)

// The film's music, made here from sine waves: soft chords, a slow pluck and a low note. Nothing is sampled, so there is no licence to keep.
const RATE = 48000
const BEAT = 60 / 92
const note = (n) => 440 * 2 ** ((n - 69) / 12)
const chords = [[57, 64, 67, 72], [53, 60, 64, 69], [48, 55, 64, 67], [55, 59, 62, 69]]

/** A 16-bit stereo WAV as long as the film. */
export function music(seconds) {
  const frames = Math.round(seconds * RATE)
  const left = new Float32Array(frames), right = new Float32Array(frames)
  const tone = (at, length, frequency, level, pan, shape) => {
    const from = Math.round(at * RATE), to = Math.min(frames, from + Math.round(length * RATE))
    for (let i = from; i < to; i++) {
      const t = (i - from) / RATE, phase = 2 * Math.PI * frequency * t
      const v = level * shape(t, length) * (Math.sin(phase) + 0.25 * Math.sin(2 * phase) + 0.08 * Math.sin(3 * phase))
      left[i] += v * (1 - pan); right[i] += v * pan
    }
  }
  const swell = (t, length) => Math.min(1, t / 0.9, (length - t) / 0.9)
  const pluck = (t) => Math.min(1, t / 0.006) * Math.exp(-t * 4.5)
  const bar = BEAT * 4
  for (let b = 0; b * bar < seconds; b++) {
    const chord = chords[b % 4], at = b * bar
    chord.forEach((n, i) => { tone(at, bar + 0.9, note(n), 0.045, 0.3 + i * 0.13, swell); tone(at, bar + 0.9, note(n) * 1.003, 0.03, 0.7 - i * 0.13, swell) })
    tone(at, bar, note(chord[0] - 12), 0.09, 0.5, swell)
    if (b < 1) continue
    ;[0, 2, 1, 3, 2, 1, 3, 2].forEach((n, i) => tone(at + i * BEAT / 2, 1.1, note(chord[n] + 12), i % 2 ? 0.05 : 0.075, i % 2 ? 0.68 : 0.32, pluck))
  }
  const data = Buffer.alloc(44 + frames * 4)
  data.write('RIFF', 0); data.writeUInt32LE(36 + frames * 4, 4); data.write('WAVEfmt ', 8); data.writeUInt32LE(16, 16)
  data.writeUInt16LE(1, 20); data.writeUInt16LE(2, 22); data.writeUInt32LE(RATE, 24); data.writeUInt32LE(RATE * 4, 28)
  data.writeUInt16LE(4, 32); data.writeUInt16LE(16, 34); data.write('data', 36); data.writeUInt32LE(frames * 4, 40)
  for (let i = 0; i < frames; i++) {
    const t = i / RATE, edge = Math.min(1, t / 1.5, (seconds - t) / 3)
    data.writeInt16LE(Math.round(Math.tanh(left[i] * edge) * 32000), 44 + i * 4)
    data.writeInt16LE(Math.round(Math.tanh(right[i] * edge) * 32000), 46 + i * 4)
  }
  return data
}

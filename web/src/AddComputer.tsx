import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import type { Account, Nearby } from './account'
import { w } from './i18n'
import { codePattern, formatCode, normalizeCode, pictures } from './linking'

/** How often the open card asks for computers that began linking nearby (MC-510). */
export const nearbyEvery = 4000
/** A code lives 5 minutes on the account server. */
const codeLife = 300

/** The computers that began linking from this network client, polled while `active` and the page is visible. */
export function useNearby(account: Account | undefined, active: boolean, onError: (error: unknown) => void) {
  const [found, setFound] = useState<{ list: Nearby['computers']; skew: number }>({ list: [], skew: 0 })
  const [visible, setVisible] = useState(() => typeof document === 'undefined' || document.visibilityState !== 'hidden')
  useEffect(() => {
    const update = () => setVisible(document.visibilityState !== 'hidden')
    document.addEventListener('visibilitychange', update)
    return () => document.removeEventListener('visibilitychange', update)
  }, [])
  useEffect(() => {
    if (!account || !active || !visible) return
    let stopped = false,
      asking = false
    const ask = () => {
      if (asking) return
      asking = true
      account
        .nearby()
        .then((answer) => {
          if (!stopped) setFound({ list: answer.computers, skew: answer.now - Date.now() / 1000 })
        })
        .catch((error: unknown) => {
          if (!stopped) onError(error)
        })
        .finally(() => {
          asking = false
        })
    }
    ask()
    const timer = setInterval(ask, nearbyEvery)
    return () => {
      stopped = true
      clearInterval(timer)
    }
  }, [account, active, visible])
  useEffect(() => {
    if (!active) setFound({ list: [], skew: 0 })
  }, [active])
  return found
}

/** Seconds a request has left, on the server's clock. Updates each second without announcing it. */
export function Countdown({ expires, skew }: { expires: number; skew: number }) {
  const left = () => Math.max(0, Math.round(expires - (Date.now() / 1000 + skew)))
  const [seconds, setSeconds] = useState(left)
  useEffect(() => {
    setSeconds(left())
    const timer = setInterval(() => {
      const next = left()
      setSeconds(next)
      if (next === 0) clearInterval(timer)
    }, 1000)
    return () => clearInterval(timer)
  }, [expires, skew])
  const time = Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0')
  return (
    <span className="countdown">
      <small>{seconds > 0 ? w('timeLeft', { time }) : w('timeUp')}</small>
      <span className="progress" aria-hidden="true">
        <i style={{ width: Math.min(100, (seconds / codeLife) * 100) + '%' }} />
      </span>
    </span>
  )
}

/** The 6 pictures of a key fingerprint, the same ones the app shows (MC-510). */
export function Pictures({ fingerprint }: { fingerprint: string }) {
  let list: string[] = []
  try {
    list = pictures(fingerprint)
  } catch {
    return null
  }
  return (
    <span className="pictures" role="img" aria-label={w('pictures') + ': ' + list.join(' ')}>
      {list.map((picture, index) => (
        <span key={index} aria-hidden="true">
          {picture}
        </span>
      ))}
    </span>
  )
}

// MC-515: the keys a Korean (2-beolsik) keyboard puts under each letter, so a code typed with the Hangul input on still reads.
const jamoKeys: Record<string, string> = {
  ㅂ: 'Q', ㅃ: 'Q', ㅈ: 'W', ㅉ: 'W', ㄷ: 'E', ㄸ: 'E', ㄱ: 'R', ㄲ: 'R', ㅅ: 'T', ㅆ: 'T', ㅛ: 'Y', ㅕ: 'U', ㅑ: 'I', ㅐ: 'O', ㅒ: 'O',
  ㅔ: 'P', ㅖ: 'P', ㅁ: 'A', ㄴ: 'S', ㅇ: 'D', ㄹ: 'F', ㅎ: 'G', ㅗ: 'H', ㅓ: 'J', ㅏ: 'K', ㅣ: 'L', ㅋ: 'Z', ㅌ: 'X', ㅊ: 'C',
  ㅍ: 'V', ㅠ: 'B', ㅜ: 'N', ㅡ: 'M',
  ㅘ: 'HK', ㅙ: 'HO', ㅚ: 'HL', ㅝ: 'NJ', ㅞ: 'NP', ㅟ: 'NL', ㅢ: 'ML',
  ㄳ: 'RT', ㄵ: 'SW', ㄶ: 'SG', ㄺ: 'FR', ㄻ: 'FA', ㄼ: 'FQ', ㄽ: 'FT', ㄾ: 'FX', ㄿ: 'FV', ㅀ: 'FG', ㅄ: 'QT',
}
const leads = 'ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ'
const vowels = 'ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ'
const tails = ['', ...'ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ']
const keysOf = (jamo: string) => jamoKeys[jamo] ?? ''

/** Hangul typed on a Korean keyboard, back to the Latin keys pressed; full-width letters to plain ones. NFKC would turn the
 * keyboard's jamo into other code points, so the two are mapped by hand. */
export function fromKeyboard(text: string) {
  let hangul = false
  const latin = [...text]
    .map((char) => {
      const code = char.charCodeAt(0)
      // Full-width Latin letters and digits, as some input methods type them.
      if (code >= 0xff01 && code <= 0xff5e) return String.fromCharCode(code - 0xfee0)
      if (code >= 0xac00 && code <= 0xd7a3) {
        hangul = true
        const index = code - 0xac00
        return (
          keysOf(leads[Math.floor(index / 588)]!) + keysOf(vowels[Math.floor((index % 588) / 28)]!) + keysOf(tails[index % 28]!)
        )
      }
      if (jamoKeys[char]) {
        hangul = true
        return jamoKeys[char]
      }
      return char
    })
    .join('')
  return { latin, hangul }
}

/** Where the caret goes in `formatted` to stay after the same count of code characters it followed in `raw`. */
function caretAfter(formatted: string, count: number) {
  if (count <= 0) return 0
  let seen = 0
  for (let i = 0; i < formatted.length; i++) {
    if (formatted[i] !== '-' && ++seen === count) return i + 1
  }
  return formatted.length
}
const codeChars = (text: string) => normalizeCode(text).replace(/[^0-9A-Z]/g, '')

/**
 * The code from the app, shown as `XXXX-XXXX` in a visible field that takes a paste of either format. A wrong code stays to
 * be fixed, Backspace steps over the dash, and letters typed in another keyboard are read or explained (MC-515).
 */
export function CodeForm({ submit }: { submit: (code: string) => void }) {
  const [text, setText] = useState('')
  const [composing, setComposing] = useState(false)
  const [hangul, setHangul] = useState(false)
  const [foreign, setForeign] = useState(false)
  const input = useRef<HTMLInputElement>(null)
  const caret = useRef<number | undefined>(undefined)
  const helpId = useId()
  const code = normalizeCode(text)
  const valid = codePattern.test(code)
  const shown = formatCode(code.replace(/[^0-9A-Z]/g, '').slice(0, 12))
  // Crockford's base32 has no U (I, L and O read as 1, 1 and 0); a 12-digit code from an older app is hex, which it covers.
  const wrong = [...new Set(code.replace(/[^0-9A-Z]/g, '').replace(/[0-9A-HJKMNP-TV-Z]/g, ''))].join(', ')
  useLayoutEffect(() => {
    if (caret.current === undefined || !input.current) return
    input.current.setSelectionRange(caret.current, caret.current)
    caret.current = undefined
  })
  function take(value: string, at: number | null) {
    const { latin, hangul: korean } = fromKeyboard(value)
    const before = fromKeyboard(value.slice(0, at ?? value.length)).latin
    // Letters outside Latin and Hangul (another script's input) cannot be read; say how to type them.
    setForeign(/[^\x00-\x7f]/.test(latin))
    setHangul(korean)
    setText(latin)
    caret.current = caretAfter(formatCode(codeChars(latin).slice(0, 12)), codeChars(before).length)
  }
  return (
    <form
      className="stack codeForm"
      autoComplete="off"
      onSubmit={(event) => {
        event.preventDefault()
        if (!valid) return
        // The text stays: if the code is wrong, the person fixes it rather than typing it all again (MC-515).
        submit(code)
      }}
    >
      <label>
        {w('code')}
        <input
          ref={input}
          name="code"
          className="code"
          required
          autoComplete="off"
          autoCapitalize="characters"
          autoCorrect="off"
          spellCheck={false}
          placeholder="XXXX-XXXX"
          maxLength={20}
          aria-describedby={'code-help ' + helpId}
          aria-invalid={wrong ? true : undefined}
          // While an input method composes, its text stays as typed; it is read once composing ends.
          value={composing ? text : shown}
          onCompositionStart={() => setComposing(true)}
          onCompositionEnd={(event) => {
            setComposing(false)
            take(event.currentTarget.value, event.currentTarget.selectionStart)
          }}
          onKeyDown={(event) => {
            // Backspace right after the dash removes the character before it, as if the dash were not there.
            const { selectionStart: from, selectionEnd: to, value } = event.currentTarget
            if (event.key !== 'Backspace' || composing || from === null || from !== to || value[from - 1] !== '-') return
            event.preventDefault()
            take(value.slice(0, from - 2) + value.slice(from), from - 2)
          }}
          onChange={(event) => {
            if (composing || (event.nativeEvent as InputEvent).isComposing) setText(event.target.value)
            else take(event.target.value, event.target.selectionStart)
          }}
        />
      </label>
      <small id="code-help">{w('codeHelp')}</small>
      <span id={helpId} className="stack">
        {wrong && <small role="alert">{w('codeLetters', { letters: wrong })}</small>}
        {hangul && !wrong && <small role="status">{w('codeHangul')}</small>}
        {foreign && <small role="alert">{w('codeLatin')}</small>}
        <small>{w('codeLife')}</small>
      </span>
      <button type="submit" className="primary" disabled={!valid}>
        {w('inspect')}
      </button>
    </form>
  )
}

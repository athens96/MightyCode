import { useEffect, useState } from 'react'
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
      <small>{w('timeLeft', { time })}</small>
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

/** The code from the app, shown as `XXXX-XXXX` in a visible field that takes a paste of either format. */
export function CodeForm({ submit }: { submit: (code: string) => void }) {
  const [text, setText] = useState('')
  const code = normalizeCode(text)
  const valid = codePattern.test(code)
  return (
    <form
      className="stack codeForm"
      autoComplete="off"
      onSubmit={(event) => {
        event.preventDefault()
        if (!valid) return
        setText('')
        submit(code)
      }}
    >
      <label>
        {w('code')}
        <input
          name="code"
          className="code"
          required
          autoComplete="off"
          autoCapitalize="characters"
          autoCorrect="off"
          spellCheck={false}
          placeholder="XXXX-XXXX"
          maxLength={20}
          aria-describedby="code-help"
          value={formatCode(code.replace(/[^0-9A-Z]/g, '').slice(0, 12))}
          onChange={(event) => setText(event.target.value)}
        />
      </label>
      <small id="code-help">{w('codeHelp')}</small>
      <button type="submit" className="primary" disabled={!valid}>
        {w('inspect')}
      </button>
    </form>
  )
}

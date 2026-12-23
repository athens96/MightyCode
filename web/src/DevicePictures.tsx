import { Pictures } from './AddComputer'
import { w } from './i18n'

/**
 * This browser's own pictures while the computer asks whether to allow it (MC-513). `device` is the browser's device id,
 * the SHA-256 of its key as base64url, which the computer derives from the certificate and shows as the same 6 pictures in
 * its prompt, and a paired phone in its card (MC-393). A copied browser name cannot copy them. Nothing for a one-time code, which has no key; an older app shows
 * no pictures, and these only say what to compare.
 */
export function DevicePictures({ device }: { device?: string }) {
  if (!device) return null
  return (
    <div className="stack" style={{ width: '100%', maxWidth: '20rem' }}>
      <Pictures fingerprint={device} />
      <small>{w('matchPictures')}</small>
    </div>
  )
}

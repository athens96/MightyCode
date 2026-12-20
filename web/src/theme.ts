// MC-506: the page's colours: the system's, or light or dark chosen here. The choice is kept in this browser's IndexedDB (the web keeps
// nothing in localStorage or sessionStorage); a browser that has none keeps it until the tab closes.
export type Theme = 'system' | 'light' | 'dark'
export const themes: readonly Theme[] = ['system', 'light', 'dark']

const dark = typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : undefined
const watchers = new Set<() => void>()
let choice: Theme = 'system'

/** The colours drawn now. The desktop's flow sheets pick theirs by `<html data-theme>`. */
export const scheme = (): 'light' | 'dark' => (choice === 'system' ? (dark?.matches ? 'dark' : 'light') : choice)
export const theme = () => choice

function apply() {
  if (typeof document !== 'undefined') document.documentElement.dataset.theme = scheme()
  for (const watcher of watchers) watcher()
}
dark?.addEventListener('change', () => {
  if (choice === 'system') apply()
})
apply()

export function subscribe(change: () => void) {
  watchers.add(change)
  return () => {
    watchers.delete(change)
  }
}

let picked = false
export function choose(next: Theme) {
  picked = true
  choice = next
  apply()
  void keep(next).catch(() => undefined)
}

/** The choice this browser kept, read once when the page starts. A choice made before it arrives wins. */
export async function restore() {
  const saved = await kept().catch(() => undefined)
  if (!picked && themes.includes(saved as Theme)) {
    choice = saved as Theme
    apply()
  }
}

const store = 'prefs'
function open() {
  return new Promise<IDBDatabase>((resolve, reject) => {
    if (typeof indexedDB === 'undefined') return reject(new Error('storage'))
    const db = indexedDB.open('mighty-web-prefs', 1)
    db.onupgradeneeded = () => db.result.createObjectStore(store)
    db.onsuccess = () => resolve(db.result)
    db.onerror = () => reject(new Error('storage'))
  })
}
async function record(value?: Theme): Promise<unknown> {
  const db = await open()
  try {
    return await new Promise<unknown>((resolve, reject) => {
      const transaction = db.transaction(store, value === undefined ? 'readonly' : 'readwrite')
      const entries = transaction.objectStore(store)
      const request = value === undefined ? entries.get('theme') : entries.put(value, 'theme')
      transaction.oncomplete = () => resolve(request.result)
      transaction.onabort = () => reject(new Error('storage'))
    })
  } finally {
    db.close()
  }
}
const kept = () => record()
const keep = (value: Theme) => record(value)

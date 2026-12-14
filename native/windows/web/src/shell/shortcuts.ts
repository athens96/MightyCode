// The window's shortcuts (spec section 8), owned by the page since the host clears its accelerators in web mode. Pure: a key
// in, the action it asks for out. The caller ignores them while a dialog is open.

export type ShortcutAction =
  | 'openFolder' | 'newPane' | 'search' | 'toggleSidebar' | 'newShell' | 'settings' | 'files' | 'help'
  | 'textLarger' | 'textSmaller' | 'textReset' | 'conversationSearch' | 'reviewQueue' | 'nextAttention'
  // MC-68: the sidebar's 워크스페이스 and 봇 tabs; MC-119: 루프 tab (⌘3 / Ctrl+3).
  | 'toggleJarvis' | 'tabWorkspaces' | 'tabBots' | 'tabLoops';

export interface ShortcutKey {
  key: string;
  code: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

export function shortcutAction(event: ShortcutKey, jarvisBeta = false): ShortcutAction | null {
  if (event.altKey || event.metaKey) return null;
  if (!event.ctrlKey) return event.key === 'F1' && !event.shiftKey ? 'help' : null;
  if (event.shiftKey) {
    if (jarvisBeta && event.code === 'KeyJ') return 'toggleJarvis';
    if (event.code === 'KeyE') return 'files';
    if (event.code === 'KeyF') return 'conversationSearch';
    if (event.code === 'KeyR') return 'reviewQueue';
    // MC-26: the newest pane waiting for the user, then the next.
    if (event.code === 'KeyU') return 'nextAttention';
    // Ctrl++ on the main keyboard is Ctrl+Shift+=.
    return event.code === 'Equal' ? 'textLarger' : null;
  }
  switch (event.code) {
    case 'KeyO': return 'openFolder';
    case 'KeyN': return 'newPane';
    case 'KeyK': return 'search';
    case 'KeyB': return 'toggleSidebar';
    case 'KeyT': return 'newShell';
    case 'Comma': return 'settings';
    case 'Equal': case 'NumpadAdd': return 'textLarger';
    case 'Minus': case 'NumpadSubtract': return 'textSmaller';
    case 'Digit0': case 'Numpad0': return 'textReset';
    case 'Digit1': return 'tabWorkspaces';
    case 'Digit2': return 'tabBots';
    case 'Digit3': return 'tabLoops';
    default: return null;
  }
}

/**
 * The Mac's shortcuts in the Rust host's build (plan D9; `import.meta.env.MODE === 'tauri'` and the host's `macos` only): ⌘ is the
 * modifier where Windows has Ctrl (M/MightyCodeApp.swift's menu keys: ⌘O ⌘N ⌘K ⌘T ⇧⌘E ⇧⌘F ⇧⌘R ⇧⌘U ⌘, ⌘= ⌘- ⌘0, ⌘1 ⌘2 for the sidebar's tabs (MC-68), ⌃⌘S for the sidebar, ⌘? for help by its character),
 * and a Ctrl key is left to the text fields (⌃K, ⌃T edit text on a Mac). The menu bar has the same keys: what the page takes here
 * the menu does not see, and what it leaves the menu runs.
 */
export function macShortcutAction(event: ShortcutKey, jarvisBeta = false): ShortcutAction | null {
  if (!event.metaKey || event.altKey) return null;
  if (event.ctrlKey) return !event.shiftKey && event.code === 'KeyS' ? 'toggleSidebar' : null;
  // ⌘? is the `?` character wherever the layout has it (Swift's `keyboardShortcut("?")`).
  if (event.key === '?') return 'help';
  if (event.shiftKey) {
    if (jarvisBeta && event.code === 'KeyJ') return 'toggleJarvis';
    if (event.code === 'KeyE') return 'files';
    if (event.code === 'KeyF') return 'conversationSearch';
    if (event.code === 'KeyR') return 'reviewQueue';
    if (event.code === 'KeyU') return 'nextAttention';
    return event.code === 'Equal' ? 'textLarger' : null;
  }
  switch (event.code) {
    case 'KeyO': return 'openFolder';
    case 'KeyN': return 'newPane';
    case 'KeyK': return 'search';
    case 'KeyT': return 'newShell';
    case 'Comma': return 'settings';
    case 'Equal': case 'NumpadAdd': return 'textLarger';
    case 'Minus': case 'NumpadSubtract': return 'textSmaller';
    case 'Digit0': case 'Numpad0': return 'textReset';
    case 'Digit1': return 'tabWorkspaces';
    case 'Digit2': return 'tabBots';
    case 'Digit3': return 'tabLoops';
    default: return null;
  }
}

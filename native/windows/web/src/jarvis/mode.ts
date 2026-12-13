export const toggleModeEvent = 'mighty:toggle-jarvis';
export function toggleMode() {
  window.dispatchEvent(new Event(toggleModeEvent));
}

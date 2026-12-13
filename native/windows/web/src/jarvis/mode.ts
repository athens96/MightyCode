export const toggleModeEvent = 'mighty:toggle-jarvis';
export function toggleMode() {
  window.dispatchEvent(new Event(toggleModeEvent));
}

// Only a Jarvis question may be cancelled by leaving. Never discard a code editor's dictation.
export const cancelJarvisCapture = 'mighty:cancel-jarvis-capture';

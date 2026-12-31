// The browser build's stand-ins for the parts of the desktop's input box (composer/Composer.tsx) that act on the computer itself:
// its cards, computer use, a style's guide, the saved prompts and dictation. They draw nothing and ask for nothing.
const nothing = () => null
export const ComposerCard = nothing
export const ComputerFields = nothing
export const Guided = nothing
export const SavedPromptsPanel = nothing
export const VoiceFieldMic = nothing
export const VoiceMicButton = nothing
export const VoiceStatusBar = nothing

const noComputer = { available: false, task: null, ready: false, reason: null, choose() {}, submit: () => Promise.resolve() }
export const useComputerChat = () => noComputer

const silent = {
  phase: 'idle',
  levels: [],
  partial: '',
  seconds: 0,
  permissionDenied: false,
  voiceError: null,
  handleKeyDown: () => false,
  startVoice() {},
  stopVoice() {},
  openPermissionSettings() {},
  dismissPermission() {},
  dismissError() {},
  onMicPointerDown() {},
  onMicPointerUp() {},
}
export const useComposerVoice = () => silent

// The events that open what the 봇 tab leads to, apart from the windows they open, so the tab does not load those (MC-522).

/** The event that opens the wizard (the 봇 tab's 봇 추가, its empty list's button). */
export const openBotWizardEvent = 'mighty:open-bot-wizard';
export function openBotWizard() {
  window.dispatchEvent(new Event(openBotWizardEvent));
}

export const quickBotEvent = 'mighty:quick-bot';
export interface QuickBotDraft { paneId: string; files: File[]; text: string; immediate?: boolean }
export function openQuickBot(paneId: string, files: File[] = [], text = '', immediate = false) {
  window.dispatchEvent(new CustomEvent<QuickBotDraft>(quickBotEvent, { detail: { paneId, files, text, immediate } }));
}

/** MC-61: the event a workspace pane row's `@name` sends so the 봇 tab shows that bot (its id the detail). */
export const showBotEvent = 'mighty:show-bot';
export function showBotInList(id: string) {
  window.dispatchEvent(new CustomEvent<string>(showBotEvent, { detail: id }));
}

/** MC-577: 봇 현황 in the window's centre. It closes as a pane, a loop or 작업 현황 takes its place (Shell.tsx). */
export const openBotBoardEvent = 'mighty:open-bot-board';
export function openBotBoard() {
  window.dispatchEvent(new Event(openBotBoardEvent));
}
export const closeBotBoardEvent = 'mighty:close-bot-board';
export function closeBotBoard() {
  window.dispatchEvent(new Event(closeBotBoardEvent));
}

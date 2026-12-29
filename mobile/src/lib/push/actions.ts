import { ApiError, type MobileClient } from '@/api/client';
import { antigravityAnswerBody, type AntigravityDecision } from '@/lib/antigravity-permission';
import { isAskAction, type AskAction, type PushAction, type PushNotificationData, type PushOutcome } from '@/lib/push/notification';
import { customTextIsValid } from '@/lib/questionnaire';

/** `POST /m1/sessions/{id}/permission`; `always` only for an Antigravity card. */
export interface PermissionBody {
  requestId: string;
  runId: string;
  allow: boolean;
  always?: boolean;
}

/** The buttons each card kind offers; 항상 허용 never on a card whose actions are once-only. */
const OFFERED: Record<string, readonly PushAction[]> = {
  claude: ['allow', 'deny'],
  antigravity: ['once', 'always', 'deny'],
  antigravityOnce: ['once', 'deny'],
};

/** The answer a button stands for, or null when the notification never offered it. */
export function answerBody(data: PushNotificationData, action: PushAction): PermissionBody | null {
  if (data.kind !== 'permission' || !data.requestId || !data.runId || !data.buttons) return null;
  if (isAskAction(action) || !(OFFERED[data.buttons] ?? []).includes(action)) return null;
  if (data.buttons === 'claude') return { requestId: data.requestId, runId: data.runId, allow: action === 'allow' };
  return antigravityAnswerBody({ id: data.requestId, runId: data.runId }, action as AntigravityDecision);
}

export interface PushActionDeps {
  isDeviceLocked(): boolean;
  respond(storageId: string, sessionId: string, body: PermissionBody): Promise<void>;
  stillPending(storageId: string, sessionId: string, requestId: string): Promise<boolean>;
}

/** What a question's button answers with: the choice at `option`, or typed `text`. */
export type AskChoice = { option: number } | { text: string };

/** The choice a question's button stands for; null for 직접 쓰기 with nothing typed. */
export function askChoice(action: AskAction, text?: string): AskChoice | null {
  if (action !== 'answerText') return { option: Number(action.slice('option'.length)) };
  const typed = text?.trim() ?? '';
  return typed === '' ? null : { text: typed };
}

/**
 * MC-569: answers a question from a notification. The pane's own copy of the question is read first: the push names only the
 * first choices, shortened, so a choice goes by its place and is sent under its full name. The host checks the answer again.
 */
export async function answerQuestion(
  client: Pick<MobileClient, 'session' | 'answer'>,
  request: { sessionId: string; requestId: string; runId?: string },
  choice: AskChoice,
  signal?: AbortSignal,
): Promise<PushOutcome> {
  const pending = async () =>
    (await client.session(request.sessionId, { signal })).permissions.find(
      (entry) => entry.id === request.requestId && (request.runId === undefined || entry.runId === request.runId),
    );
  const found = await pending();
  if (found === undefined) return 'already';
  const questions = found.questionnaire?.questions ?? [];
  const question = questions[0];
  if (question === undefined || questions.length !== 1 || question.multiSelect) return 'failed';
  const option = 'option' in choice ? question.options[choice.option] : undefined;
  if ('option' in choice ? option === undefined : !customTextIsValid(choice.text)) return 'failed';
  const answer = 'option' in choice ? { selectedOptions: [option!.label] } : { selectedOptions: [], customText: choice.text };
  try {
    await client.answer(
      request.sessionId,
      { requestId: found.id, runId: found.runId, answers: { [question.question]: answer } },
      signal,
    );
    return 'answered';
  } catch (error) {
    if (!(error instanceof ApiError) || error.status !== 409) return 'failed';
    return (await pending()) === undefined ? 'already' : 'failed';
  }
}

/**
 * Answers from a notification button; the host still decides (the same checks as the app's own
 * card). Nothing is sent while the phone is locked. A 409 is "already handled" only when the
 * request is gone from the host; otherwise the reason has to be read in the app.
 */
export async function answerFromNotification(deps: PushActionDeps, data: PushNotificationData, action: PushAction): Promise<PushOutcome> {
  const body = answerBody(data, action);
  if (body === null) return 'failed';
  if (deps.isDeviceLocked()) return 'locked';
  try {
    await deps.respond(data.storageId, data.sessionId, body);
    return body.allow ? 'allowed' : 'denied';
  } catch (error) {
    if (!(error instanceof ApiError) || error.status !== 409) return 'failed';
    try {
      return (await deps.stillPending(data.storageId, data.sessionId, body.requestId)) ? 'failed' : 'already';
    } catch {
      return 'failed';
    }
  }
}

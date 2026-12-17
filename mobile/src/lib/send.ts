import { describeError } from '@/api/client';
import type { SubmitMode, SubmitOptions, SubmitResponse } from '@/api/types';
import { parseSubmitResponse, type ParsedSubmit } from '@/lib/pending';
import type { UploadOutcome } from '@/lib/uploads';

/**
 * Upload → submit → unwind, in one place so the unwind can be tested. The host keeps at
 * most 16 open uploads per pane and holds a finished one for ten minutes, so a `submit`
 * that fails after the files went up must give them back: without that, three failed
 * sends fill the pane's slots and the fourth attempt cannot even open an upload.
 *
 * Pure: the client is injected, nothing here touches React or the store.
 */

export interface SendClient {
  submit(sessionId: string, text: string, options?: SubmitOptions): Promise<SubmitResponse>;
  cancelUpload(uploadId: string): Promise<unknown>;
}

export interface SendRequest {
  client: SendClient;
  sessionId: string;
  text: string;
  mode?: SubmitMode;
  /** Runs the chunked upload; left out when nothing is attached. */
  upload?: () => Promise<UploadOutcome>;
  /**
   * MC-444: the send's own id, given only to a "sendOnce" host. It goes with attachments too:
   * the host knows a send by its words and its files' names, types and contents, not by upload ids,
   * so a resend that uploaded the same files again is the same send, and other files are another.
   */
  sendId?: string;
}

/**
 * `accepted` is the host's word as it came (the toast reads it); `answer` is the same body
 * read by the shared rule (pending.json `submitRule`): the outcome and, from a new host,
 * the ids the session screen matches its stand-in by.
 */
export type SendResult =
  | { ok: true; accepted: string; answer: ParsedSubmit; repeat?: true }
  | { ok: false; error: string; cancelled: boolean };

export async function sendWithAttachments(request: SendRequest): Promise<SendResult> {
  let uploadIds: string[] = [];
  const options: SubmitOptions = {};
  if (request.mode) options.mode = request.mode;

  if (request.upload) {
    const outcome = await request.upload();
    // A failed or cancelled run has already cancelled every upload it opened.
    if (!outcome.ok) return { ok: false, error: outcome.error, cancelled: outcome.cancelled };
    uploadIds = outcome.uploadIds;
    if (outcome.attachmentIds.length > 0) options.attachments = outcome.attachmentIds;
  }

  if (request.sendId) options.sendId = request.sendId;

  try {
    const result = await request.client.submit(request.sessionId, request.text, options);
    const accepted = typeof result?.accepted === 'string' ? result.accepted : '';
    // MC-444: a send that had already arrived says so, so the screen tells the person nothing ran twice.
    if (result?.repeat === true) {
      // The files of a send the host already had are not needed again: let their uploads go (best effort).
      await Promise.all(uploadIds.map((uploadId) => request.client.cancelUpload(uploadId).catch(() => undefined)));
      return { ok: true, accepted, answer: parseSubmitResponse(result), repeat: true };
    }
    return { ok: true, accepted, answer: parseSubmitResponse(result) };
  } catch (error) {
    // Best effort: an upload the host already forgot answers 404, which changes nothing.
    await Promise.all(
      uploadIds.map((uploadId) => request.client.cancelUpload(uploadId).catch(() => undefined)),
    );
    return { ok: false, error: describeError(error), cancelled: false };
  }
}

/** A round button the composer offers for a draft while the pane is running. */
export type BusySend = 'queue' | 'send';

/**
 * The round button for a draft on a running pane, at the far right. A host without
 * "submit-mode" decides itself, so one send button. Otherwise the draft always queues as
 * the pane's next request: nothing joins a running turn (hosts from 0.4.35 queue a steer
 * too and always say `canSteer: false`).
 */
export function busySendChoices(options: { submitModes: boolean }): BusySend[] {
  return options.submitModes ? ['queue'] : ['send'];
}

/**
 * MC-444: which send id a draft goes out with. The same words sent again to the same pane after
 * a failure keep their id: the first try may have reached the host before the line dropped, and
 * the host then answers with that run instead of starting a second one. Once a send is answered,
 * its id is spent: the same words sent later are a new request and run again.
 */
export class SendIds {
  private readonly open = new Map<string, string>();

  constructor(private readonly mint: () => string) {}

  private static key(sessionId: string, text: string, files: string): string {
    return `${sessionId}\u0000${text.trim()}\u0000${files}`;
  }

  /** The id for sending `text` (with the files `files` names, '' without any) to `sessionId` now. */
  idFor(sessionId: string, text: string, files = ''): string {
    const key = SendIds.key(sessionId, text, files);
    const kept = this.open.get(key);
    if (kept) return kept;
    const id = this.mint();
    this.open.set(key, id);
    return id;
  }

  /** The send got an answer (`answered`): its id is spent. Without one it stays for the next try. */
  settle(sessionId: string, text: string, answered: boolean, files = ''): void {
    if (answered) this.open.delete(SendIds.key(sessionId, text, files));
  }
}

/** MC-444: what `SendIds` knows a saved prompt's send by (its id, apart from any words typed): sent again after an unclear
 *  failure it keeps its send id, so the host runs it once. */
export function savedPromptKey(promptId: string): string {
  return `\u0001saved-prompt:${promptId}`;
}

/** MC-444: which files go along with a send, as `SendIds` tells sends apart: where each was picked from, its name and size, in order
 *  (another file of the same name and size is another send). */
export function filesKey(files: readonly { uri?: string; name: string; size: number }[]): string {
  return files.map((file) => `${file.uri ?? ''}\u0000${file.name}:${file.size}`).join('|');
}

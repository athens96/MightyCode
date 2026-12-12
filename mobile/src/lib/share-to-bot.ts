import type { MobileClient } from '@/api/client';
import { t } from './i18n';
import { uploadAttachments, type PickedFile, type SliceReader } from './uploads';

/** Android shares use the same attachment tickets and submit route as the pane composer. */
export async function shareToBot(
  client: MobileClient,
  sessionId: string,
  text: string,
  files: readonly PickedFile[],
  readSlice: SliceReader,
  isCancelled: () => boolean,
): Promise<boolean> {
  if (isCancelled() || (!files.length && !text.trim())) return false;
  const uploaded = await uploadAttachments({ transport: client, sessionId, files, readSlice, isCancelled });
  if (!uploaded.ok) throw new Error(uploaded.error);
  if (isCancelled()) {
    await Promise.all(uploaded.uploadIds.map(id => client.cancelUpload(id).catch(() => undefined)));
    return false;
  }
  const message = text.trim().startsWith('/') ? '<<<\n' + text + '\n>>>' : text.trim();
  await client.submit(sessionId, message || t('attachments.prompt.default'), { attachments: uploaded.attachmentIds });
  return true;
}

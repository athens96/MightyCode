import { CAPABILITIES, type SubmitOptions, type SubmitResponse } from '@/api/types';
import { SendIds, filesKey, savedPromptKey, sendWithAttachments, type SendClient } from '@/lib/send';
import { createClient } from '@/api/client';
import type { RelayChannel } from '@/api/client';

/** MC-444: a send keeps its id across a retry after an unclear failure, and a resend the host already had says so. */

function client(answers: (SubmitResponse | Error)[]) {
  const sent: SubmitOptions[] = [];
  const fake: SendClient = {
    submit: (_session, _text, options) => {
      sent.push(options ?? {});
      const next = answers.shift();
      return next instanceof Error ? Promise.reject(next) : Promise.resolve(next as SubmitResponse);
    },
    cancelUpload: () => Promise.resolve(undefined),
  };
  return { fake, sent };
}

describe('send once (MC-444)', () => {
  it('lists the capability the host advertises', () => {
    expect(CAPABILITIES).toContain('sendOnce');
  });

  it('retries the same words with the same id, and a new send after an answer gets a new one', () => {
    let n = 0;
    const ids = new SendIds(() => `s-${++n}`);
    const first = ids.idFor('pane', '요약해 줘');
    ids.settle('pane', '요약해 줘', false);
    expect(ids.idFor('pane', '요약해 줘 ')).toBe(first);
    expect(ids.idFor('other', '요약해 줘')).not.toBe(first);
    ids.settle('pane', '요약해 줘', true);
    expect(ids.idFor('pane', '요약해 줘')).not.toBe(first);
  });

  it('sends the id, and tells a repeat from a first answer', async () => {
    const { fake, sent } = client([
      new Error('연결이 끊겼습니다'),
      { protocol: 1, accepted: 'started', outcome: 'started', entryId: 'e1', runId: 'e1', sendId: 's-1', repeat: true },
    ]);
    const lost = await sendWithAttachments({ client: fake, sessionId: 'p', text: 'hi', sendId: 's-1' });
    expect(lost.ok).toBe(false);
    const again = await sendWithAttachments({ client: fake, sessionId: 'p', text: 'hi', sendId: 's-1' });
    expect(sent.map((options) => options.sendId)).toEqual(['s-1', 's-1']);
    expect(again).toMatchObject({ ok: true, repeat: true, answer: { entryId: 'e1' } });
  });

  it('sends the id with files too, and lets the fresh uploads go when the host already had the send', async () => {
    const cancelled: string[] = [];
    const { fake, sent } = client([{ protocol: 1, accepted: 'started', entryId: 'e1', sendId: 's-9', repeat: true }]);
    fake.cancelUpload = (uploadId) => {
      cancelled.push(uploadId);
      return Promise.resolve(undefined);
    };
    const result = await sendWithAttachments({
      client: fake,
      sessionId: 'p',
      text: 'look',
      sendId: 's-9',
      upload: () => Promise.resolve({ ok: true, uploadIds: ['u'], attachmentIds: ['a'] }),
    });
    expect(sent[0]).toEqual({ attachments: ['a'], sendId: 's-9' });
    expect(result).toMatchObject({ ok: true, repeat: true });
    expect(cancelled).toEqual(['u']);
  });

  it('tells a send with other files from the same words alone', () => {
    let n = 0;
    const ids = new SendIds(() => `s-${++n}`);
    const bare = ids.idFor('pane', '봐 줘');
    const withFile = ids.idFor('pane', '봐 줘', filesKey([{ name: 'a.png', size: 10 }]));
    expect(withFile).not.toBe(bare);
    expect(ids.idFor('pane', '봐 줘', filesKey([{ name: 'a.png', size: 10 }]))).toBe(withFile);
  });

  it('tells apart two different files of the same name and size by where each was picked from', () => {
    let n = 0;
    const ids = new SendIds(() => `s-${++n}`);
    const first = ids.idFor('pane', '봐 줘', filesKey([{ uri: 'file:///cache/A1/a.png', name: 'a.png', size: 10 }]));
    const other = ids.idFor('pane', '봐 줘', filesKey([{ uri: 'file:///cache/B2/a.png', name: 'a.png', size: 10 }]));
    expect(other).not.toBe(first);
    // The same picked file sent again after a failure keeps its id.
    expect(ids.idFor('pane', '봐 줘', filesKey([{ uri: 'file:///cache/A1/a.png', name: 'a.png', size: 10 }]))).toBe(first);
  });
});

describe('a saved prompt sends once too (MC-444)', () => {
  it('keeps its send id across a retry, apart from the same words typed, and gets a new one once answered', () => {
    let n = 0;
    const ids = new SendIds(() => `s-${++n}`);
    const first = ids.idFor('pane', savedPromptKey('daily'));
    expect(ids.idFor('pane', savedPromptKey('daily'))).toBe(first);
    expect(ids.idFor('pane', 'daily')).not.toBe(first);
    expect(ids.idFor('pane', savedPromptKey('weekly'))).not.toBe(first);
    ids.settle('pane', savedPromptKey('daily'), true);
    expect(ids.idFor('pane', savedPromptKey('daily'))).not.toBe(first);
  });

  it('carries the send id to the host with the prompt, and reads the host saying it already had it', async () => {
    const calls: { method: string; path: string; body: unknown }[] = [];
    const channel: RelayChannel = {
      request: (method, path, body) => {
        calls.push({ method, path, body });
        return Promise.resolve({ status: 202, body: { protocol: 1, accepted: 'started', outcome: 'started', text: 'hi', sendId: 's-1', repeat: true } });
      },
      onNotify: () => () => undefined,
    };
    const answer = await createClient(channel).sendSavedPrompt('pane', 'daily', undefined, undefined, 's-1');
    expect(calls).toEqual([{ method: 'POST', path: '/m1/sessions/pane/prompt-send', body: { promptId: 'daily', sendId: 's-1' } }]);
    expect(answer.repeat).toBe(true);
  });
});

import { CAPABILITIES, type SubmitOptions, type SubmitResponse } from '@/api/types';
import { SendIds, sendWithAttachments, type SendClient } from '@/lib/send';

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

  it('leaves the id out when files go along, since a resend uploads them again', async () => {
    const { fake, sent } = client([{ protocol: 1, accepted: 'started' }]);
    const result = await sendWithAttachments({
      client: fake,
      sessionId: 'p',
      text: 'look',
      sendId: 's-9',
      upload: () => Promise.resolve({ ok: true, uploadIds: ['u'], attachmentIds: ['a'] }),
    });
    expect(result).toMatchObject({ ok: true });
    expect(result).not.toHaveProperty('repeat');
    expect(sent[0]).toEqual({ attachments: ['a'] });
  });
});

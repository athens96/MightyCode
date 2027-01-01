import { useEffect, useRef, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { useOffers } from '../app/offers';
import type { ComposerState } from '../composer/types';
import { activeSessionId } from '../store/store';
import { useOpenRow } from './NowRows';
import { emptyComposer, jobsOf, retryText, type Job } from './work';

function editorFor(id: string) {
  return Array.from(document.querySelectorAll<HTMLTextAreaElement>('.pane[data-session-id] textarea.composer-input'))
    .find(editor => editor.closest<HTMLElement>('.pane')?.dataset.sessionId === id);
}

function occupied(id: string) {
  const editor = editorFor(id);
  return editor && (editor.value !== '' || editor.readOnly || editor.disabled || editor.getAttribute('aria-busy') === 'true');
}

// The dashboard replaces Layout, so a fill sent here would precede the new
// composer's subscription. Wait for that exact editor, and abandon a late switch.
function whenMounted(id: string, ready: () => void) {
  const observer = new MutationObserver(check);
  const timeout = setTimeout(() => observer.disconnect(), 3000);
  function check() {
    if (!editorFor(id)) return;
    clearTimeout(timeout);
    observer.disconnect();
    ready();
  }
  observer.observe(document.body, { childList: true, subtree: true });
  check();
}

export function useRetry(job: Job) {
  const { bridge, store } = useServices();
  const offers = useOffers();
  const open = useOpenRow();
  const id = job.pane?.id;
  const sent = useStoreSelector(state => id ? state.manualSends?.[id] : undefined);
  const text = useStoreSelector(state => retryText(job, state));
  const editing = useRef(false);
  const [checked, setChecked] = useState<typeof sent>();
  const allowed = id && text && sent && ['selectSession', 'composerState', 'updateDraft', 'send'].every(
    method => offers.has(method, id) && !offers.off(method, id));
  useEffect(() => {
    editing.current = false;
    setChecked(undefined);
    if (!allowed || !id || occupied(id)) return;
    let active = true;
    void bridge.call<ComposerState>('composerState', { paneId: id }).then(c => {
      if (active && emptyComposer(c, id) && !occupied(id)) setChecked(sent);
    }, () => {});
    return () => { active = false; editing.current = false; };
  }, [allowed, id, sent, bridge]);
  if (!allowed || !id || checked !== sent || occupied(id)) return;

  function valid(target: string) {
    const state = store.getState();
    if (state.manualSends?.[target] !== sent || occupied(target)) return false;
    const current = jobsOf(state).find(item => item.key === job.key);
    return current && retryText(current, state) === text;
  }

  return { text, edit: async () => {
    if (editing.current || !valid(id)) return;
    editing.current = true;
    const before = await bridge.call<ComposerState>('composerState', { paneId: id }).catch(() => undefined);
    if (!editing.current || !emptyComposer(before, id) || !valid(id)) {
      editing.current = false;
      setChecked(undefined);
      return;
    }
    open(job);
    whenMounted(id, () => {
      // Read the attachments again after the pane switch. A draft flushed on
      // unmount, a new send, or typing while that read was in flight wins.
      void bridge.call<ComposerState>('composerState', { paneId: id }).then(c => {
        const state = store.getState();
        if (state.shell?.dashboard || activeSessionId(state) !== id || !editorFor(id)
          || !emptyComposer(c, id) || !valid(id)) return;
        store.dispatch({ kind: 'fill', paneId: id, text });
      }, () => {});
    });
  } };
}

import { useEffect } from 'react';
import { useServices } from '../app/context';
import { automaticSpeechHeld, findFinalAssistantEntry, speakAnswer, stopReadAloud } from './readAloud';
import { resolveVoiceLanguage } from './voiceModel';

/**
 * Read Answers Aloud (`MC-292`) for one agent pane, whichever view it shows (the conversation or the Mighty view): when the
 * setting is on and a turn finishes, its final answer is read once. A store-level listener, so a pane hidden behind another tab
 * speaks too (running -> completed -> running while hidden included) without waking React renders. Closing the pane stops only
 * its own answer; turning the setting off stops whatever is being read.
 */
export function useReadAloud(paneId: string, enabled: boolean): void {
  const { store } = useServices();
  useEffect(() => {
    if (!enabled || !store || typeof store.subscribe !== 'function') return undefined;
    const initial = store.getState().snapshot;
    let prevStatus = initial?.sessions.find((s) => s.id === paneId)?.status;
    let prevReadAloud = initial?.voiceReadAloud === true;
    let lastSpokenEntryId: string | null = null;
    const onStore = () => {
      const snap = store.getState().snapshot;
      const readAloud = snap?.voiceReadAloud === true;
      const live = snap?.sessions.find((s) => s.id === paneId);
      if (!readAloud) {
        if (prevReadAloud) stopReadAloud();
        prevReadAloud = false;
        if (live) prevStatus = live.status;
        return;
      }
      prevReadAloud = true;
      if (!live || live.kind === 'shell') return;
      const prev = prevStatus;
      prevStatus = live.status;
      const finished = prev === 'running' && (live.status === 'completed' || live.status === 'idle');
      if (!finished || automaticSpeechHeld()) return;
      const finalEntry = findFinalAssistantEntry(live.logs);
      if (!finalEntry || finalEntry.id === lastSpokenEntryId) return;
      lastSpokenEntryId = finalEntry.id;
      const appLang = snap.languagePreference && snap.languagePreference !== 'system'
        ? snap.languagePreference
        : (typeof document !== 'undefined' && document.documentElement.lang) || 'ko';
      speakAnswer(finalEntry.text, resolveVoiceLanguage(snap.voiceLanguage, appLang), paneId);
    };
    const unsubscribe = store.subscribe(onStore);
    return () => {
      unsubscribe();
      stopReadAloud(paneId);
    };
  }, [store, paneId, enabled]);
}

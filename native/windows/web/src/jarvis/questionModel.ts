import type { AppServices } from '../app/context';
import type { Language } from '../i18n/locale';
import { macHost } from '../shell/menu';
import type { Store, StoreState } from '../store/store';
import { destinations, type Destination } from './assistantModel';
import { localAnswer, localTopic, stripWakeWord, type LocalTopic } from './localAnswers';
import type { SystemSample } from './system';

export const maxQuestion = 4000;
export const targetPreference = 'mighty.jarvis.questionTarget.v1';

export interface Responder extends Destination {
  model: string;
  preference: string;
}

export function responders(state: StoreState): Responder[] {
  if (!macHost()) return [];
  const restricted = new Set(state.snapshot?.workspaces.filter(w => w.sandbox?.enabled).map(w => w.id));
  const prefs = state.snapshot?.phaseModels;
  const sessions = new Map(state.snapshot?.sessions.map(s => [s.id, s]));
  return destinations(state).flatMap(d => {
    const { provider, paneId } = d.target;
    if (restricted.has(d.target.workspaceId) || (provider !== 'codex' && provider !== 'claude')) return [];
    const model = sessions.get(paneId)?.model || 'default';
    // Persist only the choice. A new conversation on the same pane has a different, in-memory key.
    const aliases = provider === 'claude' && prefs
      ? [prefs.claudeMain, prefs.claudeOpusAlias, prefs.claudeSonnetAlias, prefs.claudeHaikuAlias] : undefined;
    const preference = JSON.stringify({ ...d.target, resumeId: undefined, model, aliases });
    return [{ ...d, key: JSON.stringify({ ...d.target, model, aliases }), model, preference }];
  });
}

export function readPreference() {
  try { return window.localStorage.getItem(targetPreference) || ''; }
  catch { return ''; }
}

export function setPreference(value: string) {
  try {
    if (value) window.localStorage.setItem(targetPreference, value);
    else window.localStorage.removeItem(targetPreference);
  } catch { /* The current selection still works without storage. */ }
}

export interface Exchange {
  id: string;
  question: string;
  answer: string;
  local?: LocalTopic;
  spokenLanguage: string;
}

export interface Thread {
  draft: string;
  exchanges: Exchange[];
}

// Each store represents a single open profile. Nothing from the question or answer is put on disk.
const threads = new WeakMap<Store, Map<string, Thread>>();

export function conversation(store: Store, key: string) {
  let byTarget = threads.get(store);
  if (!byTarget) threads.set(store, byTarget = new Map());
  let thread = byTarget.get(key);
  if (!thread) {
    thread = { draft: '', exchanges: [] };
    byTarget.set(key, thread);
  }
  return thread;
}

export type QuestionError = 'busy' | 'invalid' | 'unavailable' | 'timeout' | 'cancelled' | 'failed' | 'unsupported' | 'stale' | 'choose';
export type Reply = { answer: string; local?: LocalTopic } | { error: QuestionError };
const errors: readonly string[] = ['busy', 'invalid', 'unavailable', 'timeout', 'cancelled', 'failed', 'unsupported', 'stale'];
let serial = 0;

function excerpt(text: string) {
  return text.slice(0, 1500).replace(/[\uD800-\uDBFF]$/, '');
}

export function makeQuestion(services: AppServices, responder: Responder | undefined, history: Exchange[],
  text: string, language: Language, sample?: SystemSample) {
  const question = stripWakeWord(text) || text.trim();
  const id = 'j-' + Date.now() + '-' + (++serial);
  const last = history.at(-1);
  const topic = localTopic(question, last?.local);
  const matches = () => !responder || responders(services.store.getState()).some(c => c.key === responder.key);
  let cancelled = false;
  let sent = false;
  let interrupt: ((reply: Reply) => void) | undefined;
  function cancel(reason: 'cancelled' | 'timeout' = 'cancelled') {
    if (cancelled) return;
    cancelled = true;
    interrupt?.({ error: reason });
    if (sent) void services.bridge.call('jarvisCancel', { requestId: id }).catch(() => {});
  }
  async function resolveQuestion(): Promise<Reply> {
    if (cancelled) return { error: 'cancelled' };
    if (!question || question.length > maxQuestion) return { error: 'invalid' };
    if (topic) {
      const result = await localAnswer(topic, question, { services, sample, now: new Date(), language, previous: last?.answer });
      return { answer: result, local: topic === 'repeat' ? last?.local ?? topic : topic };
    }
    if (!responder) return { error: 'choose' };
    if (!matches()) return { error: 'stale' };
    // Send only this target's Q&A. Device readings, spoken briefings, code context and other targets stay here.
    const recent = history.filter(h => !h.local).slice(-4).map(h => ({
      question: excerpt(h.question), answer: excerpt(h.answer),
    }));
    sent = true;
    const response = await services.bridge.call<{answer?: string; error?: QuestionError}>('jarvisAsk', {
      target: responder.target, model: responder.model, requestId: id, question, language, history: recent,
    });
    if (cancelled) return { error: 'cancelled' };
    if (!matches()) return { error: 'stale' };
    if (response?.error) return { error: errors.includes(response.error) ? response.error : 'failed' };
    if (typeof response?.answer !== 'string' || !response.answer.trim()) return { error: 'failed' };
    return { answer: response.answer.trim() };
  }
  async function answer(): Promise<Reply> {
    // The bridge may disappear during a reload. Always release the UI, even if cancellation never returns.
    const stopped = new Promise<Reply>(resolve => { interrupt = resolve; });
    const timer = setTimeout(() => cancel('timeout'), topic ? 5_000 : 75_000);
    try {
      return await Promise.race([stopped, resolveQuestion()]);
    } finally {
      clearTimeout(timer);
      interrupt = undefined;
      sent = false;
    }
  }
  return { id, question, cancel, answer, topic };
}

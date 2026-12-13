import type { AppServices } from '../app/context';
import type { Translate } from '../i18n/locale';
import { briefing } from './briefing';
import { gigabytes, percent, ratio, type SystemSample } from './system';
import { nextJobs, workList } from './work';
import patterns from './intents.json';

// Input grammar is independent of the display language. Only bundled patterns, never user strings,
// are compiled as expressions. Speech recognition often removes spaces or adds punctuation.
const match = Object.fromEntries(Object.entries(patterns).map(([key, pattern]) => [key, new RegExp(pattern, 'iu')])) as Record<keyof typeof patterns, RegExp>;

export type LocalTopic = 'clock' | 'date' | 'brief' | 'cpu' | 'memory' | 'battery' | 'disk' | 'uptime'
  | 'work' | 'next' | 'media' | 'help' | 'cancel' | 'repeat' | 'action';

export function stripWakeWord(text: string) {
  return text.trim().replace(match.wake, '').trim();
}

function normalize(text: string) {
  return stripWakeWord(text).normalize('NFKC').toLowerCase().replace(/[?？.!。！,，、\s'’]+/g, '');
}

// Only route questions we can answer from live, bounded readings. A miss never launches a code task.
export function localTopic(text: string, previous?: LocalTopic): LocalTopic | undefined {
  const phrase = normalize(text);
  if (phrase.length > 100) return text.trimStart().startsWith('/') ? 'action' : undefined;
  if (match.cancel.test(phrase)) return 'cancel';
  if (match.repeat.test(phrase)) return 'repeat';
  if (match.help.test(phrase)) return 'help';
  if (text.trimStart().startsWith('/') || match.action.test(phrase)) return 'action';
  if (match.time.test(phrase)) {
    return match.clock.test(phrase) ? 'clock' : 'date';
  }
  if (match.brief.test(phrase)) return 'brief';
  if (match.remaining.test(phrase)) {
    return previous === 'battery' || previous === 'disk' ? previous : 'media';
  }
  // Names of streaming services alone are ambiguous. Pricing, recommendations, etc. go to Q&A.
  if (match.playbackQuery.test(phrase)
      && match.playbackNoun.test(phrase)
      && !match.mediaOther.test(phrase)) return 'media';
  if (previous === 'media' && match.trackFollowUp.test(phrase)) return 'media';
  if (match.next.test(phrase)) return 'next';
  if (match.work.test(phrase)) return 'work';
  if (match.nonMetric.test(phrase)) return;
  if (match.overview.test(phrase)) return 'brief';
  // "How much memory does Chrome use?" asks about something else. Those go to the chosen agent.
  const short = match.shortMetric.test(phrase);
  if (!short && match.otherSubject.test(phrase)) return;
  if (!short && !match.metricQuestion.test(phrase)) return;
  if (match.battery.test(phrase)) return 'battery';
  if (match.cpu.test(phrase)) return 'cpu';
  if (match.memory.test(phrase)) return 'memory';
  if (match.disk.test(phrase)) return 'disk';
  if (match.uptime.test(phrase)) return 'uptime';
}

export interface Playing {
  supported: boolean;
  playing?: boolean | null;
  title?: string | null;
  artist?: string | null;
  appName?: string | null;
  elapsedSeconds?: number | null;
  durationSeconds?: number | null;
}

function span(t: Translate, seconds: number) {
  const total = Math.max(0, Math.round(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor(total / 60) % 60;
  const secs = total % 60;
  return [
    hours && t('jarvis.ask.hours', { count: hours }),
    minutes && t('jarvis.ask.minutes', { count: minutes }),
    (secs || !total) && t('jarvis.ask.seconds', { count: secs }),
  ].filter(Boolean).join(' ');
}

function label(raw?: string | null) {
  const str = raw?.trim() ?? '';
  return /(?:\p{Cc}|:\/\/|^\/|^~\/)/u.test(str) ? '' : str.slice(0, 140);
}

export function playback(t: Translate, data: Playing | null, question: string) {
  if (!data?.supported) return t('jarvis.ask.mediaUnavailable');
  const title = label(data.title);
  const artist = label(data.artist);
  const app = label(data.appName);
  if (!title && !artist && data.playing == null && data.elapsedSeconds == null) return t('jarvis.ask.noMedia');
  if (match.coupang.test(question) && !match.coupang.test([title, artist, app].join(' '))) return t('jarvis.ask.noCoupang');
  const missing = !title || match.service.test(title) || title === app;
  const phrase = normalize(question);
  const source = [title || app || t('jarvis.ask.unknownTrack'), artist].filter(Boolean).join(' · ');
  const state = data.playing === true ? 'playing' : data.playing === false ? 'paused' : 'mediaState';
  const parts = [t('jarvis.ask.' + state, { source })];
  const total = data.durationSeconds;
  const at = data.elapsedSeconds;
  if (match.remaining.test(phrase)) {
    return at != null && total != null && Number.isFinite(at) && Number.isFinite(total) && total > 0 && at >= 0 && at <= total
      ? t('jarvis.ask.remaining', { left: span(t, total - at) })
      : t('jarvis.ask.noRemaining');
  }
  if (match.titleQuery.test(phrase)) return missing ? t('jarvis.ask.missingTitle') : source;
  if (at != null && Number.isFinite(at) && at >= 0) {
    if (total != null && Number.isFinite(total) && total > 0 && at <= total) {
      parts.push(t('jarvis.ask.playTime', { at: span(t, at), total: span(t, total), left: span(t, total - at) }));
    } else if (total == null || total === 0) parts.push(t('jarvis.ask.elapsed', { at: span(t, at) }));
  }
  if (missing) parts.push(t('jarvis.ask.missingTitle'));
  return parts.join(' ');
}

interface Options {
  services: AppServices;
  sample?: SystemSample;
  now: Date;
  language: string;
  previous?: string;
}

export async function localAnswer(topic: LocalTopic, question: string, { services, sample, now, language, previous }: Options) {
  const { t, bridge, store } = services;
  const { snapshot, shell } = store.getState();
  const unknown = t('jarvis.ask.noMetric');
  switch (topic) {
    case 'cancel': return t('jarvis.ask.cancelled');
    case 'help': return t('jarvis.ask.help');
    case 'repeat': return previous || t('jarvis.ask.noHistory');
    case 'action': return t('jarvis.ask.action');
    case 'clock': return t('jarvis.briefing.time', { hour: now.getHours(), minute: now.getMinutes() });
    case 'date': return now.toLocaleDateString(language, { dateStyle: 'full' });
    case 'media': {
      try { return playback(t, await bridge.call<Playing>('jarvisNowPlaying'), question); }
      catch { return t('jarvis.ask.mediaUnavailable'); }
    }
    case 'work':
    case 'brief': {
      const { counts } = workList(shell?.panes ?? [], snapshot?.sessions ?? [], shell?.automationApprovals);
      return topic === 'brief' ? briefing(t, now, counts.working, counts.attention, sample)
        : t('jarvis.briefing.work', { running: counts.working, waiting: counts.attention });
    }
    case 'next': {
      if (shell?.automationPaused) return t('automation.paused.banner');
      const job = snapshot?.botsEnabled === false ? null : nextJobs(shell?.bots ?? [], now.getTime())[0];
      if (!job?.nextRun) return t('jarvis.schedule.empty');
      const when = new Date(job.nextRun).toLocaleString(language, { month: 'long', day: 'numeric', hour: 'numeric', minute: '2-digit' });
      return t('jarvis.ask.next', { when, bot: label(job.handle) });
    }
    case 'uptime':
      return sample?.uptimeSeconds == null ? unknown : t('jarvis.ask.uptime', { duration: span(t, sample.uptimeSeconds) });
    case 'battery': {
      if (sample?.batteryPercent == null) return unknown;
      const battery = t('jarvis.battery', { percent: percent(sample.batteryPercent) });
      return sample.charging ? battery + '. ' + t('jarvis.ask.charging') : battery;
    }
    case 'cpu':
      return sample?.cpuPercent == null ? (sample ? t('jarvis.measuring') : unknown)
        : t('jarvis.ask.cpu', { usage: percent(sample.cpuPercent) });
    case 'memory': {
      const usage = ratio(sample?.memoryUsedBytes, sample?.memoryTotalBytes);
      if (usage == null) return unknown;
      const amount = t('jarvis.used', { used: gigabytes(sample?.memoryUsedBytes, true), total: gigabytes(sample?.memoryTotalBytes, true) });
      return [t('jarvis.memory'), amount, percent(usage)].join(' · ');
    }
    case 'disk':
      if (ratio(sample?.diskFreeBytes, sample?.diskTotalBytes) == null) return unknown;
      return t('jarvis.disk') + ' · ' + t('jarvis.free', { free: gigabytes(sample?.diskFreeBytes), total: gigabytes(sample?.diskTotalBytes) });
  }
}

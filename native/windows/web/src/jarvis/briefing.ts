import type { Translate } from '../i18n/locale';
import { percent, ratio, type SystemSample } from './system';

export const briefingOwner = 'jarvis:briefing';

// Speak only totals. Pane names, paths, messages, reminders and the contents of approval cards stay out of the briefing.
export function briefing(t: Translate, now: Date, running: number, waiting: number, sample?: SystemSample) {
  const parts = [
    t('jarvis.briefing.time', { hour: now.getHours(), minute: now.getMinutes() }),
    t('jarvis.briefing.work', { running, waiting }),
  ];
  const memory = ratio(sample?.memoryUsedBytes, sample?.memoryTotalBytes);
  if (sample?.cpuPercent != null && memory != null) {
    parts.push(t('jarvis.briefing.mac', { cpu: percent(sample.cpuPercent), memory: percent(memory) }));
  }
  if (sample?.batteryPercent != null) parts.push(t('jarvis.battery', { percent: percent(sample.batteryPercent) }));
  return parts.join(' ');
}

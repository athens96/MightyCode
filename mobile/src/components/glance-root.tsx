import { useEffect, useRef, useSyncExternalStore } from 'react';
import { useGlance } from '@/hooks/use-glance';
import { appReadings, saveAppReadings } from '@/lib/glance/push-widget';
import { glanceSettings } from '@/lib/glance/settings';
import { updateWidget, widgetShouldWrite, widgetSnapshot, type WidgetScope } from '@/lib/glance/widget';
import { useHostsStore } from '@/store/hosts';

/**
 * Publish only after the pairing index has loaded and the first observation settled, so a cold start keeps the last
 * snapshot. While every computer is asleep the kept snapshot stays (MC-432); removing a host or hiding names redraws it.
 */
export function GlanceRoot() {
  const loaded = useHostsStore((s) => s.loaded);
  const salt = useHostsStore((s) => s.clientId);
  const hosts = useHostsStore((s) => s.hosts);
  const status = useHostsStore((s) => s.status);
  const showNames = useSyncExternalStore(glanceSettings.subscribe, glanceSettings.get);
  const summary = useGlance();
  const written = useRef<WidgetScope | null>(null);
  useEffect(() => {
    if (!loaded) return;
    const scope = { hosts: hosts.map((h) => h.id).sort(), showNames };
    const write = widgetShouldWrite(summary, hosts.map((h) => status[h.id]?.reachability), scope, written.current);
    // The first settled observation fixes what the kept widget stands for, written or not.
    if (write || (!written.current && summary.hosts.length)) written.current = scope;
    if (!write) return;
    void updateWidget(widgetSnapshot(summary, salt ?? '', showNames, Date.now()));
  }, [loaded, salt, showNames, summary, hosts, status]);
  // MC-433: what the open app reads is kept per computer, so a push from one computer later combines with the others. MC-567:
  // its task rows too, for the names a push never carries.
  useEffect(() => {
    if (loaded) void saveAppReadings(appReadings(summary, { salt: salt ?? '', showNames }));
  }, [loaded, summary, salt, showNames]);
  return null;
}

import { useEffect, useSyncExternalStore } from 'react';
import { useGlance } from '@/hooks/use-glance';
import { glanceSettings } from '@/lib/glance/settings';
import { updateWidget, widgetSettled, widgetSnapshot } from '@/lib/glance/widget';
import { useHostsStore } from '@/store/hosts';

/**
 * Publish only after the pairing index has loaded and the first observation settled, so a cold start keeps the last
 * snapshot. Removing a host or hiding names also redraws an idle widget.
 */
export function GlanceRoot() {
  const loaded = useHostsStore((s) => s.loaded);
  const salt = useHostsStore((s) => s.clientId);
  const hosts = useHostsStore((s) => s.hosts);
  const status = useHostsStore((s) => s.status);
  const showNames = useSyncExternalStore(glanceSettings.subscribe, glanceSettings.get);
  const summary = useGlance();
  useEffect(() => {
    if (!loaded || !widgetSettled(summary, hosts.map((h) => status[h.id]?.reachability))) return;
    void updateWidget(widgetSnapshot(summary, salt ?? '', showNames, Date.now()));
  }, [loaded, salt, showNames, summary, hosts, status]);
  return null;
}

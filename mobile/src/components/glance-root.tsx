import { useEffect, useSyncExternalStore } from 'react';
import { useGlance } from '@/hooks/use-glance';
import { glanceSettings } from '@/lib/glance/settings';
import { updateWidget, widgetSnapshot } from '@/lib/glance/widget';
import { useHostsStore } from '@/store/hosts';

/** Publish only after the pairing index has loaded. Removing a host or hiding names also redraws an idle widget. */
export function GlanceRoot() {
  const loaded = useHostsStore((s) => s.loaded);
  const salt = useHostsStore((s) => s.clientId);
  const showNames = useSyncExternalStore(glanceSettings.subscribe, glanceSettings.get);
  const summary = useGlance();
  useEffect(() => {
    if (!loaded) return;
    void updateWidget(widgetSnapshot(summary, salt ?? '', showNames, Date.now()));
  }, [loaded, salt, showNames, summary]);
  return null;
}

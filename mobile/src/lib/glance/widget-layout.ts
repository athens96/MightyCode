import { requireOptionalNativeModule } from 'expo';

/**
 * MC-475: the home widget's layouts. `progress` (MC-570, the default) gives every task its step bar under one line of limits,
 * `limits` puts the remaining limits above the tasks, `rings` keeps two rings beside the task list and `tasks` puts the list
 * under two slim limit chips. Only the Android widget draws them all; the iPhone one is always `progress`.
 */
export type WidgetLayout = 'progress' | 'limits' | 'rings' | 'tasks';
export const WIDGET_LAYOUTS: readonly WidgetLayout[] = ['progress', 'limits', 'rings', 'tasks'];

export interface WidgetLayoutBridge {
  setHomeWidgetLayout?(layout: string): Promise<boolean>;
  getHomeWidgetLayout?(): string;
}

function isLayout(value: unknown): value is WidgetLayout {
  return WIDGET_LAYOUTS.includes(value as WidgetLayout);
}

/** The widget keeps the choice itself (it redraws without the app), so the native side is the only store. */
export function createWidgetLayout(bridge: WidgetLayoutBridge | null) {
  const supported = !!bridge?.setHomeWidgetLayout && !!bridge.getHomeWidgetLayout;
  let current: WidgetLayout = 'progress';
  if (supported) {
    try {
      const saved = bridge.getHomeWidgetLayout?.();
      if (isLayout(saved)) current = saved;
    } catch {
      // An unreadable choice shows the default.
    }
  }
  const listeners = new Set<() => void>();
  return {
    supported,
    get: () => current,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    async set(layout: WidgetLayout): Promise<void> {
      if (!supported || !isLayout(layout)) throw new Error('unsupported');
      if (!(await bridge.setHomeWidgetLayout?.(layout))) throw new Error('not saved');
      current = layout;
      for (const listener of listeners) listener();
    },
  };
}

function nativeBridge(): WidgetLayoutBridge | null {
  try {
    return requireOptionalNativeModule<WidgetLayoutBridge>('MightyLiveProgress');
  } catch {
    return null;
  }
}

export const widgetLayout = createWidgetLayout(nativeBridge());

import notifee, { type IOSNotificationCategory } from 'react-native-notify-kit';

import { language } from '@/lib/i18n';
import { PUSH_BUTTONS, type PushButtons } from '@/lib/push/message';
import { actionsFor } from '@/lib/push/notification';

/**
 * iOS notification categories for permission alerts (MC-286): the same buttons as on Android (`actionsFor`). A long
 * press shows them; iOS asks to unlock the phone before it runs one (`authenticationRequired`), and the answer goes out
 * in the background like Android's (`handleNotificationEvent`).
 */
const WITH_BUTTONS: readonly PushButtons[] = PUSH_BUTTONS.filter((buttons) => buttons !== 'none');

/** The category of a permission alert with these buttons; undefined for one without buttons. */
export function iosCategoryFor(buttons: string | undefined): string | undefined {
  return WITH_BUTTONS.includes(buttons as PushButtons) ? `permission-${buttons}` : undefined;
}

export function iosCategories(): IOSNotificationCategory[] {
  return WITH_BUTTONS.map((buttons) => ({
    id: `permission-${buttons}`,
    actions: actionsFor(buttons).map((action) => ({
      id: action.id,
      title: action.title,
      authenticationRequired: true,
      destructive: action.id === 'deny',
      foreground: false,
    })),
  }));
}

let registeredFor: string | null = null;

/** Registers the categories once per language (their button titles are localized). */
export async function ensureIosCategories(): Promise<void> {
  const lang = language();
  if (registeredFor === lang) return;
  const set = (notifee as { setNotificationCategories?: (categories: IOSNotificationCategory[]) => Promise<void> })
    .setNotificationCategories;
  if (typeof set !== 'function') return;
  await set.call(notifee, iosCategories());
  registeredFor = lang;
}

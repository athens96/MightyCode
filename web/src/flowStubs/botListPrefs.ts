// The web keeps nothing in web storage: the bot list's grouping and folded groups stay in this tab.
const kept = new Map<string, string>()
export const keptPref = (key: string): string | null => kept.get(key) ?? null
export function keepPref(key: string, value: string) {
  kept.set(key, value)
}

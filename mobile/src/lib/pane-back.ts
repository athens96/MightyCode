/**
 * MC-484: back from a pane goes up to the agent list, not to the screen opened just before it.
 *
 * A pane is reached from many places — the 현황 tab, a host screen, another pane's fork or
 * continuation mark, a compare run, a loop, a bot, a notification. The list of agents is the
 * pane's parent, so once a pane shows, the screens between it and the nearest list below it
 * are taken off the stack. The header's back button, Android's back and the iOS edge swipe
 * then all land on that list, with no back handler of our own to keep in step with them.
 */

/** The root stack's screens that list a computer's agents. */
const LIST_SCREENS = new Set(['(tabs)', 'host/[hostId]/index']);

export interface StackRouteLike {
  key: string;
  name: string;
}

/**
 * The routes to keep so the pane at `paneKey` sits straight on the nearest agent list below
 * it, or `undefined` when nothing needs to change: the pane is not in the stack, no list is
 * below it, or the list is already right below it. Routes above the pane (none, while it is
 * the screen on top) stay where they are.
 */
export function paneUpRoutes<Route extends StackRouteLike>(
  routes: readonly Route[],
  paneKey: string,
): Route[] | undefined {
  const pane = routes.findIndex((route) => route.key === paneKey);
  if (pane <= 0) return undefined;
  let list = pane - 1;
  while (list >= 0 && !LIST_SCREENS.has(routes[list]!.name)) list -= 1;
  if (list < 0 || list === pane - 1) return undefined;
  return [...routes.slice(0, list + 1), ...routes.slice(pane)];
}

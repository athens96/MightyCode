// MC-522: what the page drawing a component may do. The desktop window offers everything. The web client draws the same lists and
// reports with fewer rights, and leaves out a control whose call it cannot make instead of showing one that would fail.
import { createContext, useContext } from 'react';

export interface Offers {
  /** Whether the host method can be asked for here at all (on `id`, when it is about one loop or pane); a control for one that
   *  cannot is not drawn. */
  has: (method: string, id?: string) => boolean;
  /** Offered, but not now (no right to it, or its answer would be a refusal): the control is drawn disabled. */
  off: (method: string, id?: string) => boolean;
}

export const OffersContext = createContext<Offers>({ has: () => true, off: () => false });

export function useOffers(): Offers {
  return useContext(OffersContext);
}

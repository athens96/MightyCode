import { useState } from 'react';

/** Whether an input method is composing in an editor (a Hangul syllable not yet done), by the handlers that editor takes. */
export function useComposition() {
  const [composing, setComposing] = useState(false);
  const [handlers] = useState(() => {
    let over: ReturnType<typeof setTimeout> | undefined;
    const set = (value: boolean) => { clearTimeout(over); setComposing(value); };
    return {
      onCompositionStart: () => set(true),
      onCompositionEnd: () => set(false),
      // No composition outlives the focus. WebKit can tell its end after the blur, or to the element focused next: one turn later it is over, heard or not.
      onBlur: () => { clearTimeout(over); over = setTimeout(() => setComposing(false)); },
    };
  });
  return { composing, handlers };
}

// Web Worker for off-main-thread Shiki syntax highlighting (MC-303).
import type { HighlightWorkerRequest, HighlightWorkerResponse } from './codeHighlight';
import { tokenizeWithShiki } from './shikiCore';

interface WorkerScope {
  addEventListener(type: 'message', listener: (event: MessageEvent<HighlightWorkerRequest>) => void): void;
  postMessage(message: HighlightWorkerResponse): void;
}

const workerSelf = globalThis as unknown as WorkerScope;

if (typeof workerSelf.addEventListener === 'function' && typeof workerSelf.postMessage === 'function') {
  workerSelf.addEventListener('message', (event) => {
    const request = event.data;
    if (!request || typeof request.id !== 'number') return;
    void tokenizeWithShiki(request.code, request.grammar, request.theme)
      .then((lines) => {
        workerSelf.postMessage({ id: request.id, lines });
      })
      .catch(() => {
        workerSelf.postMessage({ id: request.id, lines: null });
      });
  });
}

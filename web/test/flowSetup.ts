// jsdom draws no boxes: the diagram's viewport gets a phone-sized room, measured as a browser's ResizeObserver would.
export function roomForDiagram(width = 390, height = 700) {
  const box = (name: 'clientWidth' | 'clientHeight', size: number) =>
    Object.defineProperty(HTMLElement.prototype, name, {
      configurable: true,
      get(this: HTMLElement) {
        return this.closest('.desk-flow') ? size : 0
      },
    })
  box('clientWidth', width)
  box('clientHeight', height)
  globalThis.ResizeObserver ??= class {
    constructor(private readonly changed: ResizeObserverCallback) {}
    observe() {
      queueMicrotask(() => this.changed([], this as unknown as ResizeObserver))
    }
    unobserve() {}
    disconnect() {}
  }
}

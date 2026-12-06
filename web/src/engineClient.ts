// Thin promise wrapper around the engine Web Worker. A search cannot be
// interrupted from outside WASM, so cancelling recreates the worker.

type Pending = { resolve: (v: any) => void; reject: (e: unknown) => void };

export class EngineClient {
  private worker!: Worker;
  private seq = 0;
  private pending = new Map<number, Pending>();

  constructor() {
    this.spawn();
  }

  private spawn(): void {
    this.worker = new Worker(new URL('./engine.worker.ts', import.meta.url), { type: 'module' });
    this.worker.onmessage = (e: MessageEvent<{ id: number; result?: unknown; error?: string }>) => {
      const p = this.pending.get(e.data.id);
      if (!p) return;
      this.pending.delete(e.data.id);
      if (e.data.error) p.reject(new Error(e.data.error));
      else p.resolve(e.data.result);
    };
  }

  request<T>(msg: Record<string, unknown>): Promise<T> {
    const id = ++this.seq;
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.worker.postMessage({ ...msg, id });
    });
  }

  get busy(): boolean {
    return this.pending.size > 0;
  }

  cancel(): void {
    for (const p of this.pending.values()) p.reject(new Error('cancelled'));
    this.pending.clear();
    this.worker.terminate();
    this.spawn();
  }
}

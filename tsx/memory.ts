import type { BackendFactory, StorageBackend, StoredEntry } from "./backend";

export interface MemoryOptions {
  initialValues?: Record<string, string>;
  readDelayMs?: number;
}

export function memoryBackend(options: MemoryOptions = {}): BackendFactory {
  return () => new MemoryBackend(options);
}

class MemoryBackend implements StorageBackend {
  private readonly values: Map<string, string>;
  private readonly readDelayMs: number;
  private queue: Promise<unknown> = Promise.resolve();

  constructor(options: MemoryOptions) {
    this.values = new Map(Object.entries(options.initialValues ?? {}));
    this.readDelayMs = options.readDelayMs ?? 0;
  }

  private inOrder<T>(operation: () => T): Promise<T> {
    const run = this.queue.then(operation);
    this.queue = run.then(
      () => undefined,
      () => undefined,
    );
    return run;
  }

  read(key: string): Promise<string | null> {
    const snapshot = this.queue.then(() => this.values.get(key) ?? null);
    if (this.readDelayMs === 0) return snapshot;
    return snapshot.then(
      (value) =>
        new Promise<string | null>((resolve) => {
          setTimeout(() => resolve(value), this.readDelayMs);
        }),
    );
  }

  write(key: string, value: string): Promise<void> {
    return this.inOrder(() => {
      this.values.set(key, value);
    });
  }

  delete(key: string): Promise<void> {
    return this.inOrder(() => {
      this.values.delete(key);
    });
  }

  containsKey(key: string): Promise<boolean> {
    return this.inOrder(() => this.values.has(key));
  }

  readAll(): Promise<StoredEntry[]> {
    return this.inOrder(() =>
      [...this.values.entries()]
        .map(([key, value]) => ({ key, value }))
        .sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0)),
    );
  }

  deleteAll(): Promise<void> {
    return this.inOrder(() => {
      this.values.clear();
    });
  }

  isProtectedDataAvailable(): Promise<boolean> {
    return Promise.resolve(true);
  }

  onProtectedDataChange(): () => void {
    return () => {};
  }
}

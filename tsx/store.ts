import type { BackendFactory, StorageBackend, StoredEntry } from "./backend";
import { asStorageError, checkKey } from "./errors";
import { memoryBackend } from "./memory";
import type { SecureStorageOptions } from "./options";

export interface SecureStorageConfig extends SecureStorageOptions {
  backend: BackendFactory;
}

export type ValueListener = (value: string | null) => void;

export class SecureStorage {
  private readonly backend: StorageBackend;
  private readonly listeners = new Map<string, Set<ValueListener>>();

  constructor(config: SecureStorageConfig) {
    const { backend, ...options } = config;
    this.backend = backend(options);
  }

  static memory(initialValues?: Record<string, string>): SecureStorage {
    return new SecureStorage({ backend: memoryBackend({ initialValues }) });
  }

  async write({ key, value }: { key: string; value: string | null }): Promise<void> {
    checkKey(key);
    try {
      if (value === null) await this.backend.delete(key);
      else await this.backend.write(key, value);
    } catch (error) {
      throw asStorageError(error, key);
    }
    this.notify(key, value);
  }

  async read({ key }: { key: string }): Promise<string | null> {
    checkKey(key);
    try {
      return await this.backend.read(key);
    } catch (error) {
      throw asStorageError(error, key);
    }
  }

  async containsKey({ key }: { key: string }): Promise<boolean> {
    checkKey(key);
    try {
      return await this.backend.containsKey(key);
    } catch (error) {
      throw asStorageError(error, key);
    }
  }

  async delete({ key }: { key: string }): Promise<void> {
    checkKey(key);
    try {
      await this.backend.delete(key);
    } catch (error) {
      throw asStorageError(error, key);
    }
    this.notify(key, null);
  }

  async readAll(): Promise<StoredEntry[]> {
    try {
      return await this.backend.readAll();
    } catch (error) {
      throw asStorageError(error);
    }
  }

  async deleteAll(): Promise<void> {
    try {
      const keys = this.listeners.size === 0 ? [] : (await this.backend.readAll()).map((e) => e.key);
      await this.backend.deleteAll();
      for (const key of keys) this.notify(key, null);
    } catch (error) {
      throw asStorageError(error);
    }
  }

  registerListener({ key, listener }: { key: string; listener: ValueListener }): () => void {
    checkKey(key);
    let set = this.listeners.get(key);
    if (set === undefined) {
      set = new Set();
      this.listeners.set(key, set);
    }
    set.add(listener);
    return () => this.unregisterListener({ key, listener });
  }

  unregisterListener({ key, listener }: { key: string; listener: ValueListener }): void {
    const set = this.listeners.get(key);
    if (set === undefined) return;
    set.delete(listener);
    if (set.size === 0) this.listeners.delete(key);
  }

  unregisterAllListenersForKey({ key }: { key: string }): void {
    this.listeners.delete(key);
  }

  unregisterAllListeners(): void {
    this.listeners.clear();
  }

  listenerCount(key?: string): number {
    if (key !== undefined) return this.listeners.get(key)?.size ?? 0;
    let count = 0;
    for (const set of this.listeners.values()) count += set.size;
    return count;
  }

  async isCupertinoProtectedDataAvailable(): Promise<boolean> {
    try {
      return await this.backend.isProtectedDataAvailable();
    } catch (error) {
      throw asStorageError(error);
    }
  }

  onCupertinoProtectedDataAvailabilityChanged(listener: (available: boolean) => void): () => void {
    return this.backend.onProtectedDataChange(listener);
  }

  private notify(key: string, value: string | null): void {
    const set = this.listeners.get(key);
    if (set === undefined) return;
    for (const listener of [...set]) {
      try {
        listener(value);
      } catch {
        console.error(`a secure storage listener for ${JSON.stringify(key)} threw`);
      }
    }
  }
}

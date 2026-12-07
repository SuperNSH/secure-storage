import type { SecureStorageOptions } from "./options";

export interface StoredEntry {
  key: string;
  value: string;
}

export interface StorageBackend {
  read(key: string): Promise<string | null>;
  write(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
  containsKey(key: string): Promise<boolean>;
  readAll(): Promise<StoredEntry[]>;
  deleteAll(): Promise<void>;
  isProtectedDataAvailable(): Promise<boolean>;
  onProtectedDataChange(listener: (available: boolean) => void): () => void;
}

export type BackendFactory = (options: SecureStorageOptions) => StorageBackend;

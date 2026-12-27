import { NativeSecureStorage, type AppleStoreOptions, type StoreOptions } from "nsh-secure-storage/native";
import type { BackendFactory, StorageBackend, StoredEntry } from "./backend";
import { asStorageError, storageError } from "./errors";
import type { MacOSOptions, SecureStorageOptions } from "./options";

export const rustBackend: BackendFactory = (options) => new RustBackend(options);

const DEFAULT_NAME = "nsh_secure_storage";

function defined<T extends object>(options: T): T {
  return Object.fromEntries(Object.entries(options).filter(([, value]) => value !== undefined)) as T;
}

function appleOptions(options: MacOSOptions): AppleStoreOptions {
  const { authenticationUI, creationDate, lastModifiedDate, ...rest } = options;
  return defined({
    ...rest,
    authenticationUi: authenticationUI,
    creationDate: creationDate?.getTime(),
    lastModifiedDate: lastModifiedDate?.getTime(),
  });
}

function iosOptions({ storeName, iOptions = {}, mOptions = {} }: SecureStorageOptions): MacOSOptions {
  const options: MacOSOptions = { ...iOptions };
  const name = iOptions.accountName ?? storeName ?? DEFAULT_NAME;
  if (mOptions.accountName !== undefined && mOptions.accountName !== name) {
    options.previousAccountName ??= mOptions.accountName;
  }
  if (mOptions.groupId !== undefined && mOptions.groupId !== iOptions.groupId) {
    options.previousGroupId ??= mOptions.groupId;
  }
  return options;
}

function macosOptions({ iOptions = {}, mOptions = {} }: SecureStorageOptions): MacOSOptions {
  const { previousAccountName: _name, previousGroupId: _group, ...shared } = iOptions;
  return { ...shared, ...mOptions };
}

function storeOptions(options: SecureStorageOptions): StoreOptions {
  const { storeName, aOptions, lOptions, wOptions, webOptions } = options;
  return defined<StoreOptions>({
    storeName,
    ios: appleOptions(iosOptions(options)),
    macos: appleOptions(macosOptions(options)),
    android: aOptions && defined(aOptions),
    linux: lOptions && defined(lOptions),
    windows: wOptions && defined(wOptions),
    web: webOptions && defined(webOptions),
  });
}

class RustBackend implements StorageBackend {
  private readonly native: NativeSecureStorage;

  constructor(options: SecureStorageOptions) {
    try {
      this.native = new NativeSecureStorage(storeOptions(options));
    } catch {
      throw storageError("ERR_SECURE_STORAGE_NOT_AVAILABLE");
    }
  }

  async read(key: string): Promise<string | null> {
    return this.settle(() => this.native.read(key), key);
  }

  async write(key: string, value: string): Promise<void> {
    await this.settle(() => this.native.write(key, value), key);
  }

  async delete(key: string): Promise<void> {
    await this.settle(() => this.native.delete(key), key);
  }

  async containsKey(key: string): Promise<boolean> {
    return this.settle(() => this.native.containsKey(key), key);
  }

  async readAll(): Promise<StoredEntry[]> {
    return this.settle(() => this.native.readAll());
  }

  async deleteAll(): Promise<void> {
    await this.settle(() => this.native.deleteAll());
  }

  async isProtectedDataAvailable(): Promise<boolean> {
    return this.settle(() => this.native.protectedDataAvailable());
  }

  onProtectedDataChange(listener: (available: boolean) => void): () => void {
    return this.native.onProtectedDataChange(listener);
  }

  private async settle<T>(operation: () => Promise<T>, key?: string): Promise<T> {
    try {
      return await operation();
    } catch (error) {
      throw asStorageError(error, key);
    }
  }
}

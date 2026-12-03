import { batch, cleanup, signal } from "nsh";
import { asStorageError, type SecureStorageError } from "./errors";
import type { SecureStorage } from "./store";

export type SecureValueState = "loading" | "ready" | "error";

export interface SecureValue {
  value(): string | null | undefined;
  state(): SecureValueState;
  error(): SecureStorageError | null;
  refresh(): void;
}

export interface UseSecureValueOptions {
  storage: SecureStorage;
}

export function useSecureValue(key: string, options: UseSecureValueOptions): SecureValue {
  const { storage } = options;
  const value = signal<string | null | undefined>(undefined);
  const state = signal<SecureValueState>("loading");
  const failure = signal<SecureStorageError | null>(null);
  let alive = true;
  let latest = 0;

  const show = (next: string | null) => {
    batch(() => {
      value.set(next);
      state.set("ready");
      failure.set(null);
    });
  };

  const stop = storage.registerListener({
    key,
    listener: (next) => {
      latest += 1;
      show(next);
    },
  });

  const load = () => {
    const id = ++latest;
    storage.read({ key }).then(
      (found) => {
        if (alive && id === latest) show(found);
      },
      (error: unknown) => {
        if (!alive || id !== latest) return;
        batch(() => {
          failure.set(asStorageError(error, key));
          state.set("error");
        });
      },
    );
  };

  cleanup(() => {
    alive = false;
    latest += 1;
    stop();
  });

  load();

  return {
    value: () => value(),
    state: () => state(),
    error: () => failure(),
    refresh: () => {
      if (alive) load();
    },
  };
}

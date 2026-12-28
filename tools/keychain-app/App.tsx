import { host, mount, signal, Text, View } from "nsh";
import { SecureStorage, SecureStorageError, useSecureValue } from "nsh-secure-storage";
import { rustBackend } from "nsh-secure-storage/rust";

const keychainPath = typeof host.params?.keychainPath === "string" ? host.params.keychainPath : undefined;

const mOptions =
  keychainPath === undefined
    ? { appId: "dev.supernsh.securestorage.keychain" }
    : { usesDataProtectionKeychain: false, keychainPath };

const storage = new SecureStorage({ backend: rustBackend, mOptions });
const other = new SecureStorage({ backend: rustBackend, storeName: "other-store", mOptions });

const status = signal("idle");

function codeOf(error: unknown): string {
  return error instanceof SecureStorageError ? error.code : "unknown error";
}

function presence(value: string | null): string {
  return value === null ? "absent" : "present";
}

function Action(props: { id: string; label: string; run: () => Promise<string> }) {
  const press = () => {
    props.run().then(
      (text) => status.set(text),
      (error: unknown) => status.set(codeOf(error)),
    );
  };
  return (
    <Text testID={props.id} role="button" onPress={press} class="rounded-(--radius) bg-muted px-3 py-2">
      {props.label}
    </Text>
  );
}

function App() {
  const token = useSecureValue("token", { storage });
  return (
    <View class="flex-1 gap-3 p-4">
      <Text testID="status" class="text-foreground">{status()}</Text>
      <Text testID="token" class="text-foreground">{`token ${token.state()}`}</Text>
      <Action id="save" label="Save" run={() => storage.write({ key: "token", value: "demo-value" }).then(() => "saved")} />
      <Action id="load" label="Load" run={() => storage.read({ key: "token" }).then(presence)} />
      <Action id="remove" label="Remove" run={() => storage.delete({ key: "token" }).then(() => "removed")} />
      <Action id="other-load" label="Load from the other store" run={() => other.read({ key: "token" }).then((v) => `other ${presence(v)}`)} />
      <Action id="other-clear" label="Clear the other store" run={() => other.deleteAll().then(() => "other cleared")} />
      <Action id="watch" label="Watch protected data" run={() => {
        const stop = storage.onCupertinoProtectedDataAvailabilityChanged(() => {});
        stop();
        return storage.isCupertinoProtectedDataAvailable().then((a) => `watched ${a}`);
      }} />
    </View>
  );
}

mount(App);

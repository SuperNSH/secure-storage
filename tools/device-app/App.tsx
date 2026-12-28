import { mount, signal, Text, View } from "nsh";
import { SecureStorage, SecureStorageError } from "nsh-secure-storage";
import { rustBackend } from "nsh-secure-storage/rust";

const storage = new SecureStorage({ backend: rustBackend, storeName: "device-test" });
const strict = new SecureStorage({
  backend: rustBackend,
  storeName: "device-test",
  aOptions: { enforceBiometrics: true },
});

const status = signal("idle");

function codeOf(error: unknown): string {
  return error instanceof SecureStorageError ? error.code : "unknown error";
}

function describe(value: string | null): string {
  if (value === null) return "absent";
  return value === "demo-value" ? "intact" : "changed";
}

function Action(props: { id: string; label: string; run: () => Promise<string> }) {
  const press = () => {
    status.set("working");
    props.run().then(
      (text) => status.set(text),
      (error: unknown) => status.set(`failed ${codeOf(error)}`),
    );
  };
  return (
    <Text testID={props.id} role="button" onPress={press} class="rounded-(--radius) bg-muted px-3 py-2">
      {props.label}
    </Text>
  );
}

function App() {
  return (
    <View class="flex-1 gap-3 p-4">
      <Text testID="status" class="text-foreground">{status()}</Text>
      <Action id="save" label="Save" run={() => storage.write({ key: "token", value: "demo-value" }).then(() => "saved")} />
      <Action id="load" label="Load" run={() => storage.read({ key: "token" }).then(describe)} />
      <Action id="list" label="List" run={() => storage.readAll().then((all) => `listed ${all.map((entry) => entry.key).join(",")}`)} />
      <Action id="remove" label="Remove" run={() => storage.delete({ key: "token" }).then(() => "removed")} />
      <Action id="clear" label="Clear" run={() => storage.deleteAll().then(() => "cleared")} />
      <Action id="protect" label="Save protected" run={() => strict.write({ key: "second", value: "demo-value" }).then(() => "protected")} />
    </View>
  );
}

mount(App);

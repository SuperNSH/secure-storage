import { host, mount, signal, Text, View } from "nsh";
import { SecureStorage, SecureStorageError, useSecureValue } from "nsh-secure-storage";
import { hostBackend } from "nsh-secure-storage/host";

const storage = host.available()
  ? new SecureStorage({ backend: hostBackend, iOptions: { accountName: "nsh-secure-storage-demo" } })
  : SecureStorage.memory();

const status = signal("idle");

function codeOf(error: unknown): string {
  return error instanceof SecureStorageError ? error.code : "unknown error";
}

function App() {
  const remembered = useSecureValue("remembered", { storage });
  const run = (action: () => Promise<string>) => {
    action().then(
      (text) => status.set(text),
      (error: unknown) => status.set(codeOf(error)),
    );
  };
  return (
    <View class="flex-1 gap-3 p-4">
      <Text testID="title" class="text-foreground">nsh-secure-storage demo</Text>
      <Text testID="embedded" class="text-muted-foreground">
        {host.available() ? "embedded: the host's store" : "standalone: a memory store"}
      </Text>
      <Text testID="status" class="text-foreground">{status()}</Text>
      <Text testID="value" class="text-foreground">
        {`remembered ${remembered.value() ?? "none"}`}
      </Text>
      <Text testID="error" class="text-destructive">{remembered.error()?.code ?? ""}</Text>
      <Text testID="save" role="button" onPress={() => run(() => storage.write({ key: "remembered", value: "yes" }).then(() => "saved"))} class="rounded-(--radius) bg-muted px-3 py-2">
        Remember
      </Text>
      <Text testID="read" role="button" onPress={() => run(() => storage.read({ key: "remembered" }).then((value) => `read ${value ?? "none"}`))} class="rounded-(--radius) bg-muted px-3 py-2">
        Read
      </Text>
      <Text testID="forget" role="button" onPress={() => run(() => storage.delete({ key: "remembered" }).then(() => "forgot"))} class="rounded-(--radius) bg-muted px-3 py-2">
        Forget
      </Text>
    </View>
  );
}

mount(App);

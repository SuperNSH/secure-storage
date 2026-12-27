import { host, mount, signal, Text, View } from "nsh";
import { SecureStorage, SecureStorageError, useSecureValue } from "nsh-secure-storage";
import { hostBackend } from "nsh-secure-storage/host";
import { rustBackend } from "nsh-secure-storage/rust";

const APP_ID = "dev.supernsh.securestorage.demo";
const STORE = "nsh-secure-storage-demo";

const storage = host.available()
  ? new SecureStorage({ backend: hostBackend, iOptions: { accountName: STORE } })
  : new SecureStorage({
      backend: rustBackend,
      storeName: STORE,
      mOptions: { appId: APP_ID },
      lOptions: { appId: APP_ID },
      wOptions: { appId: APP_ID },
    });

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
        {host.available() ? "embedded: the host's store" : "standalone: this system's secret store"}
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

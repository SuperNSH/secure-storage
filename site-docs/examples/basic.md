---
title: Basic remember-me screen
summary: Save, show and forget one secret value.
---

## Complete screen

This screen uses the crate's store and follows the value with `useSecureValue`.

```tsx
import { mount, signal, Text, View } from "nsh";
import { SecureStorage, SecureStorageError, useSecureValue } from "nsh-secure-storage";
import { rustBackend } from "nsh-secure-storage/rust";

const storage = new SecureStorage({ backend: rustBackend });
const status = signal("idle");

function run(work: Promise<void>) {
  work.then(
    () => status.set("done"),
    (error: unknown) => status.set(error instanceof SecureStorageError ? error.code : "unknown error"),
  );
}

function App() {
  const remembered = useSecureValue("remembered", { storage });

  return (
    <View class="flex-1 gap-3 p-4">
      <Text>{status()}</Text>
      <Text>{remembered.value() ?? "none"}</Text>
      <Text role="button" onPress={() => run(storage.write({ key: "remembered", value: "yes" }))}>Remember</Text>
      <Text role="button" onPress={() => run(storage.delete({ key: "remembered" }))}>Forget</Text>
    </View>
  );
}

mount(App);
```

The repository's [demo app](https://github.com/SuperNSH/secure-storage/blob/master/examples/demo/App.tsx) uses the host backend instead, and [examples/rust-app](https://github.com/SuperNSH/secure-storage/blob/master/examples/rust-app/src/lib.rs) has a Rust screen with a headless test.

import { open, test } from "nsh/test";

const KEYCHAIN = "/tmp/nsh-secure-storage-throwaway.keychain-db";

test("the Rust store saves, loads and removes a value in a file keychain", async () => {
  const app = await open("../App.tsx", { clock: {}, host: { params: { keychainPath: KEYCHAIN } } });
  await app.press("id:remove");
  await app.waitFor("text:removed");
  await app.press("id:load");
  await app.waitFor("text:absent");
  await app.press("id:save");
  await app.waitFor("text:saved");
  await app.press("id:load");
  await app.waitFor("text:present");
  await app.press("id:other-load");
  await app.waitFor("text:other absent");
  await app.press("id:other-clear");
  await app.waitFor("text:other cleared");
  await app.press("id:load");
  await app.waitFor("text:present");
  await app.press("id:watch");
  await app.waitFor("text:watched true");
  await app.press("id:remove");
  await app.waitFor("text:removed");
  await app.press("id:load");
  await app.waitFor("text:absent");
});

test("an unsigned process with default options uses the default keychain", async () => {
  const app = await open("../App.tsx", { clock: {} });
  await app.press("id:save");
  await app.waitFor("text:saved");
  await app.press("id:load");
  await app.waitFor("text:present");
  await app.press("id:remove");
  await app.waitFor("text:removed");
});

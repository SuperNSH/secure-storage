import { open, test } from "nsh/test";

const slow = { timeout: 60000 };

test("asking for protection without a screen lock fails and keeps the value", async () => {
  const app = await open("../App.tsx", { clock: {} });
  await app.press("id:clear");
  await app.waitFor("text:cleared", slow);
  await app.press("id:save");
  await app.waitFor("text:saved", slow);
  await app.press("id:protect");
  await app.waitFor("text:/^failed ERR_SECURE_STORAGE_/", slow);
  await app.press("id:load");
  await app.waitFor("text:intact", slow);
}, 240000);

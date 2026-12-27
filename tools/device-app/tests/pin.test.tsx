import { open, test } from "nsh/test";

const slow = { timeout: 90000 };

test("turning protection on re-keys the stored value behind the screen lock", async () => {
  const app = await open("../App.tsx", { clock: {} });
  await app.press("id:clear");
  await app.waitFor("text:cleared", slow);
  await app.press("id:save");
  await app.waitFor("text:saved", slow);
  await app.press("id:protect");
  await app.waitFor("text:protected", slow);
  await app.press("id:load");
  await app.waitFor("text:intact", slow);
  await app.press("id:list");
  await app.waitFor("text:listed second,token", slow);
  await app.press("id:clear");
  await app.waitFor("text:cleared", slow);
}, 400000);

import { expect, open, test } from "nsh/test";

const slow = { timeout: 60000 };

test("a value survives a new run of the app and can be removed", async () => {
  const first = await open("../App.tsx", { clock: {} });
  await first.press("id:clear");
  await first.waitFor("text:cleared", slow);
  await first.press("id:load");
  await first.waitFor("text:absent", slow);
  await first.press("id:save");
  await first.waitFor("text:saved", slow);

  const second = await open("../App.tsx", { clock: {} });
  await second.press("id:load");
  await second.waitFor("text:intact", slow);
  await second.press("id:list");
  await second.waitFor("text:listed token", slow);
  await second.press("id:remove");
  await second.waitFor("text:removed", slow);
  await second.press("id:load");
  await second.waitFor("text:absent", slow);
  expect(second.text("id:status")).toBe("absent");
}, 240000);

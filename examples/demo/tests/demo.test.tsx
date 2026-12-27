import { open, test } from "nsh/test";

test("a saved value is still there in a new run of the app", async () => {
  const first = await open("../App.tsx", { clock: {} });
  await first.press("id:forget");
  await first.waitFor("text:forgot");
  await first.press("id:save");
  await first.waitFor("text:saved");

  const second = await open("../App.tsx", { clock: {} });
  await second.press("id:read");
  await second.waitFor("text:read yes");
  await second.press("id:forget");
  await second.waitFor("text:forgot");
});

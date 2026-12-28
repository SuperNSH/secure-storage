import { expect, open, test } from "nsh/test";

async function fresh() {
  const app = await open("./App.tsx");
  await app.press("role:button[Delete all]");
  await app.waitFor("text:cleared");
  return app;
}

const RELOADING = ["no host that takes test steps is connected", "the host left"];

function reloading(error: unknown): boolean {
  return RELOADING.some((message) => String(error).includes(message));
}

async function reload(app: Awaited<ReturnType<typeof open>>) {
  try {
    await app.press("role:button[Reload]");
  } catch (error) {
    if (!reloading(error)) throw error;
  }
  const deadline = Date.now() + 10_000;
  for (;;) {
    try {
      if (app.shows("text:idle")) return;
    } catch (error) {
      if (!reloading(error)) throw error;
    }
    if (Date.now() > deadline) throw new Error("the page did not load again in 10 s");
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

test("a value is written, read, listed, checked and deleted", async () => {
  const app = await fresh();
  await app.press("role:button[Write]");
  await app.waitFor("text:written");
  await app.press("role:button[Read]");
  await app.waitFor("text:read [s3cret-test-value]");
  await app.press("role:button[List]");
  await app.waitFor("text:list [token]");
  await app.press("role:button[Contains]");
  await app.waitFor("text:contains true");
  await app.press("role:button[Delete]");
  await app.waitFor("text:deleted");
  await app.press("role:button[Contains]");
  await app.waitFor("text:contains false");
  await app.press("role:button[Read]");
  await app.waitFor("text:read [none]");
});

test("an empty value is a value, not an absent one", async () => {
  const app = await fresh();
  await app.press("role:button[Write empty]");
  await app.waitFor("text:empty written");
  await app.press("role:button[Read]");
  await app.waitFor("text:read []");
  await app.press("role:button[Contains]");
  await app.waitFor("text:contains true");
});

test("several writes at once all land", async () => {
  const app = await fresh();
  await app.press("role:button[Write three]");
  await app.waitFor("text:three written");
  await app.press("role:button[List]");
  await app.waitFor("text:list [a,b,c]");
});

test("every value is listed when both database reads finish before the engine runs again", async () => {
  const app = await fresh();
  await app.press("role:button[Write three]");
  await app.waitFor("text:three written");
  await app.press("role:button[Slow timers]");
  await app.waitFor("text:timers slowed");
  await app.press("role:button[List]");
  await app.waitFor("text:list [a,b,c]");
});

test("delete all removes every value", async () => {
  const app = await fresh();
  await app.press("role:button[Write three]");
  await app.waitFor("text:three written");
  await app.press("role:button[Delete all]");
  await app.waitFor("text:cleared");
  await app.press("role:button[List]");
  await app.waitFor("text:list []");
});

test("a key with a NUL character is refused with its code", async () => {
  const app = await fresh();
  await app.press("role:button[Write nul]");
  await app.waitFor("text:error ERR_SECURE_STORAGE_INVALID_KEY");
});

test("a value written by one page is read by the next load of it", async () => {
  const app = await fresh();
  await app.press("role:button[Write]");
  await app.waitFor("text:written");
  await reload(app);
  await app.press("role:button[Read]");
  await app.waitFor("text:read [s3cret-test-value]");
});

test("a write whose transaction aborts is an error, not a success", async () => {
  const app = await fresh();
  await app.press("role:button[Write]");
  await app.waitFor("text:written");
  await app.press("role:button[Abort writes]");
  await app.waitFor("text:writes abort");
  await app.press("role:button[Write]");
  await app.waitFor("text:error ERR_SECURE_STORAGE_BACKEND");
});

test("a damaged entry is an error, not an absent value", async () => {
  const app = await fresh();
  await app.press("role:button[Write]");
  await app.waitFor("text:written");
  await app.press("role:button[Damage values]");
  await app.waitFor("text:values damaged");
  await app.press("role:button[Read]");
  await app.waitFor("text:error ERR_SECURE_STORAGE_CORRUPT");
  await app.press("role:button[List]");
  await app.waitFor("text:error ERR_SECURE_STORAGE_CORRUPT");
});

test("a lost key is reported, never replaced, and delete all recovers", async () => {
  const app = await fresh();
  await app.press("role:button[Write]");
  await app.waitFor("text:written");
  await app.press("role:button[Drop key]");
  await app.waitFor("text:key dropped");
  await app.press("role:button[Read]");
  await app.waitFor("text:error ERR_SECURE_STORAGE_KEY_MISSING");
  await app.press("role:button[Write]");
  await app.waitFor("text:error ERR_SECURE_STORAGE_KEY_MISSING");
  await app.press("role:button[Delete all]");
  await app.waitFor("text:cleared");
  await app.press("role:button[Write]");
  await app.waitFor("text:written");
  await app.press("role:button[Read]");
  await app.waitFor("text:read [s3cret-test-value]");
});

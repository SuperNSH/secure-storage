const SLOW_TIMER_MS = 50;

function slowTimers() {
  const pageSetTimeout = globalThis.setTimeout;
  globalThis.setTimeout = (callback, delay = 0, ...args) =>
    pageSetTimeout(callback, Math.max(delay, SLOW_TIMER_MS), ...args);
}

export async function createHost() {
  return {
    call(name) {
      throw new Error(`no host function ${name}`);
    },
    post(name) {
      if (name === "page.reload") location.reload();
      if (name === "page.slow-timers") slowTimers();
    },
  };
}

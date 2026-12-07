export async function createHost() {
  return {
    call(name) {
      throw new Error(`no host function ${name}`);
    },
    post(name) {
      if (name === "page.reload") location.reload();
    },
  };
}

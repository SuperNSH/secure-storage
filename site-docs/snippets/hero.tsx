
import { SecureStorage } from "nsh-secure-storage";
import { rustBackend } from "nsh-secure-storage/rust";

const storage = new SecureStorage({ backend: rustBackend });

export async function saveToken(token: string) {
  await storage.write({ key: "token", value: token });
  return storage.read({ key: "token" });
}

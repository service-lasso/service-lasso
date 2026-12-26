import { X509Certificate } from "node:crypto";
import { constants } from "node:fs";
import { lstat, open } from "node:fs/promises";
import path from "node:path";

const limit = 32 * 1024;
async function inspect(root: string, kind: "leaf" | "authority", now: number) {
  const missing = { kind, status: "unavailable", days: null, algorithm: null };
  try {
    const directory = path.join(root, "data");
    const file = path.join(directory, kind === "leaf" ? "mkcert.pem" : "rootCA.pem");
    if (!(await lstat(root)).isDirectory() || !(await lstat(directory)).isDirectory()) return missing;
    const before = await lstat(file);
    if (!before.isFile() || before.nlink !== 1 || before.size > limit) return missing;
    const handle = await open(file, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
    try {
      const stat = await handle.stat();
      if (!stat.isFile() || stat.ino !== before.ino || stat.dev !== before.dev || stat.size !== before.size) return missing;
      const bytes = Buffer.alloc(stat.size);
      if ((await handle.read(bytes)).bytesRead !== stat.size) return missing;
      const cert = new X509Certificate(bytes);
      const type = cert.publicKey.asymmetricKeyType;
      const algorithm = type === "rsa" ? "RSA" : type === "ec" ? "ECDSA" : "other";
      const end = Date.parse(cert.validTo);
      const days = Math.max(0, Math.ceil((end - now) / 86_400_000));
      const status = now < Date.parse(cert.validFrom) ? "pending" : now >= end ? "expired" : days <= 30 ? "expiring" : "valid";
      return { kind, status, days, algorithm };
    } finally {
      await handle.close();
    }
  } catch {
    return missing;
  }
}

export async function certificateInventory(root?: string, now = Date.now()) {
  return { rows: root ? await Promise.all([inspect(root, "leaf", now), inspect(root, "authority", now)]) : [] };
}

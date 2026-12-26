import { createHash } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import { join, toNamespacedPath } from "node:path";

// Seed the normal offline receipt layout with a generated, non-running payload.
// A verified cache hit is required. The fake release must never be fetched.
export async function catalogFixture(work, catalog) {
  const hash = (data) => createHash("sha256").update(data).digest("hex");
  const data = "local SDK installation fixture";
  const sha256 = hash(data);
  const source = { type: "github-release", repo: "fixture/catalog", tag: "v1" };
  const platform = {
    assetName: "test.zip",
    archiveType: "zip",
    command: "fixture",
    sha256,
  };
  const selection = {
    service_id: "pinned",
    version: "1",
    host: { platform: process.platform, arch: process.arch },
    platform_key: "default",
    repo: source.repo,
    tag: source.tag,
    asset_name: platform.assetName,
    archive_type: "zip",
    asset_url: null,
    sha256,
    checksum_asset: null,
    command: "fixture",
    args: [],
  };
  const next = "new fixture data";
  const candidate = { tag: "v2", sha256: hash(next) };
  await seed(selection, data);
  await seed({ ...selection, ...candidate }, next);
  async function seed(selection, data) {
    const sha256 = hash(data);
    const active = toNamespacedPath(
      join(
        work,
        ".service-lasso",
        "native-state",
        "services",
        "artifacts",
        hash(JSON.stringify(selection)),
      ),
    );
    const payload = join(active, "payload");
    await mkdir(payload, { recursive: true, mode: 0o700 });
    await writeFile(join(payload, "fixture"), data, { mode: 0o600 });
    await writeFile(
      join(active, "receipt.json"),
      JSON.stringify({
        selection,
        sha256,
        size: data.length,
        root: payload,
        command: join(payload, "fixture"),
        args: [],
        reused: false,
        files: { fixture: sha256 },
      }),
    );
  }
  await mkdir(join(catalog, "pinned"), { recursive: true });
  await writeFile(
    join(catalog, "pinned", "service.json"),
    JSON.stringify({
      id: "pinned",
      name: "Pinned",
      enabled: false,
      updates: { mode: "install", track: "v2", candidate },
      version: "1",
      artifact: { kind: "archive", source, platforms: { default: platform } },
    }),
  );
}

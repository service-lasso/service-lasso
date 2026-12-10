import { createServer } from "node:http";
import { mkdir, mkdtemp, writeFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { ZipArchive } from "./zip-fixture.mjs";
export async function catalogFixture() {
  const root = await mkdtemp(path.join(os.tmpdir(), "v2-catalog-"));
  const servicesRoot = path.join(root, "services"),
    workspaceRoot = path.join(root, "workspace");
  await mkdir(servicesRoot);
  await mkdir(workspaceRoot);
  const archive = (version) => {
    const zip = new ZipArchive();
    zip.addFile(
      "package/service.json",
      Buffer.from(
        JSON.stringify({
          id: "catalog-service",
          name: "Catalog service",
          description: "Fixture",
          version,
          healthcheck: { type: "process" },
        }),
      ),
    );
    zip.addFile("package/data.txt", Buffer.from(version));
    return zip.toBuffer();
  };
  let bytes = archive("v1");
  let base;
  const server = createServer((req, res) => {
    if (req.url.startsWith("/repos/")) {
      res.setHeader("content-type", "application/json");
      res.end(
        JSON.stringify([
          {
            tag_name: "v1",
            draft: false,
            prerelease: false,
            assets: [{ name: "service.zip", browser_download_url: `${base}/service.zip` }],
          },
        ]),
      );
    } else if (req.url === "/service.zip") res.end(bytes);
    else {
      res.statusCode = 404;
      res.end();
    }
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  base = `http://127.0.0.1:${server.address().port}`;
  const catalogUrl = path.join(root, "catalog.json");
  await writeFile(
    catalogUrl,
    JSON.stringify({
      schemaVersion: "1",
      catalogId: "fixture",
      updatedAt: "2026-12-10",
      defaults: {
        publisher: "Fixture",
        trustStatus: "approved",
        manifestPath: "service.json",
        releaseAsset: { namePattern: "^service\\.zip$", required: true },
      },
      entries: [
        {
          packageId: "different-package",
          displayName: "Fixture token=PRIVATE_CANARY",
          summary: "Fixture",
          category: "databases",
          repository: { owner: "fixture", name: "fixture", url: "https://example.invalid/fixture" },
        },
      ],
    }),
  );
  return {
    root,
    context: {
      servicesRoot,
      workspaceRoot,
      catalogUrl,
      githubApiBaseUrl: base,
      generation: "catalog-test-generation",
    },
    mutate() {
      bytes = archive("v2");
    },
    async close() {
      await new Promise((resolve) => server.close(resolve));
      await rm(root, { recursive: true, force: true });
    },
  };
}

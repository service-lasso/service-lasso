import test from "node:test";
import assert from "node:assert/strict";
import os from "node:os";
import path from "node:path";
import { readFile, mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { ZipArchive } from "./helpers/zip-fixture.mjs";
import {
  artifactCommandArchitectureMismatch,
  describeSpawnError,
  detectExecutableArchitecture,
  executableArchitectureMismatch,
} from "../dist/runtime/setup/executable-architecture.js";
import { selectArtifactPlatform } from "../dist/runtime/setup/artifact-platform.js";
import { serviceArtifactSupportsHostPlatform } from "../dist/runtime/cli/bootstrap.js";
import { acquireInstallArtifact } from "../dist/runtime/setup/acquire.js";
import { startApiServer } from "../dist/server/index.js";
import { makeTempServicesRoot, writeManifest, ensureTestSecretsBrokerReady } from "./test-helpers.js";

const MACHO_CPU = { x64: 0x01000007, arm64: 0x0100000c };
const ELF_MACHINE = { x64: 0x3e, arm64: 0xb7 };
const PE_MACHINE = { x64: 0x8664, arm64: 0xaa64 };

function machO(arch) {
  const header = Buffer.alloc(32);
  header.writeUInt32LE(0xfeedfacf, 0);
  header.writeUInt32LE(MACHO_CPU[arch], 4);
  return header;
}
function universal(...archs) {
  const header = Buffer.alloc(8 + archs.length * 20);
  header.writeUInt32BE(0xcafebabe, 0);
  header.writeUInt32BE(archs.length, 4);
  archs.forEach((arch, index) => header.writeUInt32BE(MACHO_CPU[arch], 8 + index * 20));
  return header;
}
function elf(arch) {
  const header = Buffer.alloc(64);
  Buffer.from([0x7f, 0x45, 0x4c, 0x46, 2, 1]).copy(header, 0);
  header.writeUInt16LE(ELF_MACHINE[arch], 18);
  return header;
}
function pe(arch) {
  const header = Buffer.alloc(0x100);
  header.write("MZ", 0, "latin1");
  header.writeUInt32LE(0x80, 0x3c);
  header.writeUInt32LE(0x00004550, 0x80);
  header.writeUInt16LE(PE_MACHINE[arch], 0x84);
  return header;
}
const nativeHeader = { darwin: machO, linux: elf, win32: pe };
const foreignArch = (arch) => (arch === "arm64" ? "x64" : "arm64");

test("AC-2031-1 executable headers report format and CPU architecture", () => {
  assert.deepEqual(detectExecutableArchitecture(machO("arm64")), { format: "mach-o", archs: ["arm64"] });
  assert.deepEqual(detectExecutableArchitecture(machO("x64")), { format: "mach-o", archs: ["x64"] });
  assert.deepEqual(detectExecutableArchitecture(universal("x64", "arm64")), { format: "mach-o", archs: ["x64", "arm64"] });
  assert.deepEqual(detectExecutableArchitecture(elf("x64")), { format: "elf", archs: ["x64"] });
  assert.deepEqual(detectExecutableArchitecture(elf("arm64")), { format: "elf", archs: ["arm64"] });
  assert.deepEqual(detectExecutableArchitecture(pe("x64")), { format: "pe", archs: ["x64"] });
  assert.deepEqual(detectExecutableArchitecture(pe("arm64")), { format: "pe", archs: ["arm64"] });
  assert.equal(detectExecutableArchitecture(Buffer.from("#!/bin/sh\necho hi\n")).format, "unknown");
  assert.equal(detectExecutableArchitecture(Buffer.alloc(2)).format, "unknown");
  const javaClass = Buffer.alloc(16); javaClass.writeUInt32BE(0xcafebabe, 0); javaClass.writeUInt32BE(0x00000041, 4);
  assert.equal(detectExecutableArchitecture(javaClass).format, "unknown", "Java class files are not universal binaries");
});

test("AC-2031-2 host compatibility rejects foreign CPU and OS formats, allows universal, Rosetta and scripts", () => {
  // The reported Intel Mac case: arm64-only Mach-O on darwin-x64.
  assert.match(executableArchitectureMismatch(detectExecutableArchitecture(machO("arm64")), "darwin", "x64"), /mach-o arm64.*darwin-x64/);
  assert.equal(executableArchitectureMismatch(detectExecutableArchitecture(universal("x64", "arm64")), "darwin", "x64"), null);
  assert.equal(executableArchitectureMismatch(detectExecutableArchitecture(machO("x64")), "darwin", "x64"), null);
  assert.equal(executableArchitectureMismatch(detectExecutableArchitecture(machO("x64")), "darwin", "arm64"), null, "Rosetta 2");
  assert.equal(executableArchitectureMismatch(detectExecutableArchitecture(pe("x64")), "win32", "arm64"), null, "Windows on Arm emulation");
  assert.match(executableArchitectureMismatch(detectExecutableArchitecture(elf("arm64")), "linux", "x64"), /elf arm64/);
  assert.match(executableArchitectureMismatch(detectExecutableArchitecture(elf("x64")), "linux", "arm64"), /elf x64/);
  assert.match(executableArchitectureMismatch(detectExecutableArchitecture(elf("x64")), "darwin", "x64"), /cannot run/);
  assert.match(executableArchitectureMismatch(detectExecutableArchitecture(pe("x64")), "linux", "x64"), /cannot run/);
  assert.equal(executableArchitectureMismatch(detectExecutableArchitecture(Buffer.from("#!/usr/bin/env node\n")), "darwin", "x64"), null);
});

test("AC-2031-3 contained artifact commands are inspected; PATH commands and escapes are not", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "core-2031-cmd-"));
  try {
    await writeFile(path.join(root, "echo-service"), machO("arm64"));
    await writeFile(path.join(root, "universal"), universal("x64", "arm64"));
    await writeFile(path.join(root, "script.sh"), "#!/bin/sh\n");
    assert.match(await artifactCommandArchitectureMismatch(root, "./echo-service", "darwin", "x64"), /artifact command \.\/echo-service: executable is mach-o arm64/);
    assert.equal(await artifactCommandArchitectureMismatch(root, "./echo-service", "darwin", "arm64"), null);
    assert.equal(await artifactCommandArchitectureMismatch(root, "./universal", "darwin", "x64"), null);
    assert.equal(await artifactCommandArchitectureMismatch(root, "./script.sh", "darwin", "x64"), null);
    assert.equal(await artifactCommandArchitectureMismatch(root, "node", "darwin", "x64"), null);
    assert.equal(await artifactCommandArchitectureMismatch(root, "./missing", "darwin", "x64"), null);
    assert.equal(await artifactCommandArchitectureMismatch(root, "./../outside", "darwin", "x64"), null);
    assert.equal(await artifactCommandArchitectureMismatch(null, "./echo-service", "darwin", "x64"), null);
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("AC-2031-4 spawn EBADARCH and ENOEXEC are described as architecture problems", () => {
  const badArch = Object.assign(new Error("spawn Unknown system error -86"), { errno: -86, code: "Unknown system error -86" });
  assert.match(describeSpawnError(badArch, "darwin", "x64"), /EBADARCH: .*darwin-x64 host.*needs a darwin-x64 build/);
  assert.match(describeSpawnError(new Error("spawn Unknown system error -86"), "darwin", "x64"), /EBADARCH/);
  assert.match(describeSpawnError(Object.assign(new Error("spawn ENOEXEC"), { code: "ENOEXEC" }), "linux", "x64"), /ENOEXEC: .*linux-x64/);
  assert.equal(describeSpawnError(Object.assign(new Error("spawn ENOENT"), { code: "ENOENT", errno: -2 })), "spawn ENOENT");
  assert.equal(describeSpawnError("plain"), "plain");
});

test("AC-2031-5 arm64-only baseline darwin assets are not offered to Intel Macs", async () => {
  for (const serviceId of ["echo-service", "openobserve"]) {
    const manifest = JSON.parse(await readFile(new URL(`../services/${serviceId}/service.json`, import.meta.url), "utf8"));
    const item = { manifest, serviceRoot: "/unused", manifestPath: "/unused/service.json" };
    assert.equal(Object.hasOwn(manifest.artifact.platforms, "darwin"), false, `${serviceId} must not map bare darwin to an arm64-only asset`);
    assert.equal(selectArtifactPlatform(manifest.artifact.platforms, "darwin", "arm64")?.platformKey, "darwin-arm64");
    assert.equal(selectArtifactPlatform(manifest.artifact.platforms, "darwin", "x64"), null);
    assert.equal(serviceArtifactSupportsHostPlatform(item, "darwin", "x64"), false);
    assert.equal(serviceArtifactSupportsHostPlatform(item, "darwin", "arm64"), true);
    assert.equal(serviceArtifactSupportsHostPlatform(item, "linux", "x64"), true);
    assert.equal(serviceArtifactSupportsHostPlatform(item, "win32", "x64"), true);
  }
});

test("AC-2031-6 acquisition refuses an artifact whose command this host cannot run", async () => {
  const header = nativeHeader[process.platform];
  if (!header) return;
  const root = await mkdtemp(path.join(os.tmpdir(), "core-2031-acquire-"));
  const serviceRoot = path.join(root, "services", "arch-fixture");
  await mkdir(serviceRoot, { recursive: true });
  const binaryName = process.platform === "win32" ? "tool.exe" : "tool";
  const archives = {
    "foreign.zip": (() => { const zip = new ZipArchive(); zip.addFile(binaryName, header(foreignArch(process.arch))); return zip.toBuffer(); })(),
    "native.zip": (() => { const zip = new ZipArchive(); zip.addFile(binaryName, header(process.arch === "arm64" ? "arm64" : "x64")); return zip.toBuffer(); })(),
  };
  const server = createServer((request, response) => {
    const name = request.url?.slice(1);
    if (name && archives[name]) { response.end(archives[name]); return; }
    response.setHeader("content-type", "application/json");
    response.end(JSON.stringify({ tag_name: "2026.1.1", assets: Object.keys(archives).map((asset) => ({
      name: asset, browser_download_url: `http://127.0.0.1:${server.address().port}/${asset}`,
    })) }));
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const item = (assetName) => ({ serviceRoot, manifestPath: path.join(serviceRoot, "service.json"), manifest: {
    id: "arch-fixture", name: "Architecture fixture", version: "2026.1.1",
    artifact: {
      kind: "archive",
      source: { type: "github-release", repo: "fixture/arch", tag: "2026.1.1", api_base_url: `http://127.0.0.1:${server.address().port}` },
      platforms: { [process.platform]: { assetName, archiveType: "zip", command: `./${binaryName}` } },
    },
  } });
  try {
    if (process.arch === "x64" || process.arch === "arm64") {
      const nativeAllowed = process.platform === "darwin" && process.arch === "arm64";
      const foreign = acquireInstallArtifact(item("foreign.zip"));
      if (nativeAllowed) await foreign; // x64 under Rosetta is runnable on Apple silicon
      else await assert.rejects(foreign, /cannot run on this host: artifact command \.\/tool(\.exe)?: executable is/);
    }
    await rm(path.join(serviceRoot, ".state"), { recursive: true, force: true });
    const acquired = await acquireInstallArtifact(item("native.zip"));
    assert.equal(acquired.assetName, "native.zip");
  } finally {
    await new Promise((resolve) => server.close(resolve));
    await rm(root, { recursive: true, force: true });
  }
});

test("AC-2031-7 an installed artifact the host cannot run is unavailable to start and preview refuses it", async (t) => {
  const header = nativeHeader[process.platform];
  if (!header || !["x64", "arm64"].includes(process.arch)) { t.skip("no native header fixture for this host"); return; }
  if (process.platform === "darwin" && process.arch === "arm64") { t.skip("x64 is runnable on Apple silicon via Rosetta 2"); return; }
  for (const [label, arch, expectAvailable] of [["foreign", foreignArch(process.arch), false], ["native", process.arch, true]]) {
    const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot(`core-2031-${label}-`);
    const binaryName = process.platform === "win32" ? "tool.exe" : "tool";
    await writeManifest(servicesRoot, "arch-fixture", {
      id: "arch-fixture", name: "Architecture fixture", description: "Installed artifact architecture fixture", version: "1.0.0",
      artifact: { kind: "archive", source: { type: "github-release", repo: "fixture/arch", tag: "1" },
        platforms: { [process.platform]: { assetName: "tool.tar.gz", archiveType: "tar.gz", command: `./${binaryName}` } } },
    });
    const serviceRoot = path.join(servicesRoot, "arch-fixture");
    const extractedPath = path.join(serviceRoot, ".state", "extracted", "current");
    await mkdir(extractedPath, { recursive: true });
    await writeFile(path.join(extractedPath, binaryName), header(arch), { mode: 0o755 });
    await writeFile(path.join(serviceRoot, ".state", "install.json"), JSON.stringify({ installed: true, artifact: {
      sourceType: "github-release", repo: "fixture/arch", tag: "1", assetName: "tool.tar.gz", archiveType: "tar.gz",
      extractedPath, command: `./${binaryName}`, args: [],
    } }));
    await ensureTestSecretsBrokerReady(workspaceRoot);
    const server = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
    try {
      const availability = await (await fetch(`${server.url}/api/operator/v2/services/arch-fixture/lifecycle-availability`)).json();
      const start = availability.data.capabilities.find((entry) => entry.id === "service_start");
      assert.equal(start.availability.available, expectAvailable, `${label} service_start availability`);
      if (!expectAvailable) assert.equal(start.availability.reasonCode, "dependency_blocked");
      const revision = availability.data.definitionRevision;
      const preview = await fetch(`${server.url}/api/operator/v2/services/arch-fixture/preview`, {
        method: "POST", headers: { "content-type": "application/json" },
        body: JSON.stringify({ actionId: "service_start", definitionRevision: revision, expectedRevision: revision, input: {} }),
      });
      const body = await preview.json();
      if (expectAvailable) {
        assert.equal(preview.status, 200);
        assert.equal(body.data.confirmation.required, true);
      } else {
        assert.equal(preview.status, 422, "typed refusal instead of an accepted, confirmable start");
        assert.equal(body.error.code, "dependency_blocked");
        assert.notEqual(body.error.code, "internal_error");
      }
    } finally {
      await server.stop().catch(() => undefined);
      await rm(tempRoot, { recursive: true, force: true });
    }
  }
});

test("AC-2031-8 a service with no artifact for this host is refused by preview with a typed reason, not internal_error", async () => {
  const { tempRoot, servicesRoot, workspaceRoot } = await makeTempServicesRoot("core-2031-no-host-artifact-");
  const otherPlatform = process.platform === "darwin" ? "linux" : "darwin";
  await writeManifest(servicesRoot, "no-host-artifact-fixture", {
    id: "no-host-artifact-fixture", name: "Architecture fixture", description: "No artifact for this host", version: "1.0.0",
    artifact: { kind: "archive", source: { type: "github-release", repo: "fixture/arch", tag: "1" },
      platforms: { [`${otherPlatform}-arm64`]: { assetName: "tool.tar.gz", archiveType: "tar.gz", command: "./tool" } } },
  });
  await ensureTestSecretsBrokerReady(workspaceRoot);
  const server = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
  try {
    const availability = await (await fetch(`${server.url}/api/operator/v2/services/no-host-artifact-fixture/lifecycle-availability`)).json();
    const revision = availability.data.definitionRevision;
    for (const actionId of ["service_install", "service_start"]) {
      const entry = availability.data.capabilities.find((capability) => capability.id === actionId);
      assert.equal(entry.availability.available, false, `${actionId} is unavailable`);
      assert.equal(entry.availability.reasonCode, "dependency_blocked");
      const preview = await fetch(`${server.url}/api/operator/v2/services/no-host-artifact-fixture/preview`, {
        method: "POST", headers: { "content-type": "application/json" },
        body: JSON.stringify({ actionId, definitionRevision: revision, expectedRevision: revision, input: {} }),
      });
      const body = await preview.json();
      assert.equal(preview.status, 422, `${actionId} preview is a typed refusal`);
      assert.equal(body.error.code, "dependency_blocked");
      assert.equal(body.error.retryability, "new_preview");
    }
  } finally {
    await server.stop().catch(() => undefined);
    await rm(tempRoot, { recursive: true, force: true });
  }
});

// This directory contains only one run's public catalog payload and
// disposable child trials. No workspace is reused by a second consumer.
import assert from "node:assert/strict";
import { lstat, realpath } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

export async function brokerTrial(args) {
  if (!args.length) return { parent: tmpdir(), flags: [], cache: root => join(root,"cache") };
  assert.equal(args.length, 2);
  const [flag, parent] = args;
  assert.ok(flag === "--suite-cache" && /^lasso-acceptance-[a-zA-Z0-9_-]+$/.test(basename(parent)));
  const cache = join(parent,"cache");
  for (const path of [parent,cache]) {
    const info = await lstat(path);
    assert.ok(info.isDirectory() && info.uid === process.getuid() &&
      (info.mode & 0o7777) === 0o700 && await realpath(path) === path, "invalid Broker test directory");
  }
  return { parent, flags: [flag], cache: () => cache };
}

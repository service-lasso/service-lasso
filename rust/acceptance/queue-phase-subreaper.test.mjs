// This exercises refusal and cleanup only; it does not prove queue recovery.
import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { fileURLToPath } from "node:url";
import { createHash } from "node:crypto";
import { readFileSync, realpathSync } from "node:fs";

const wrapper = fileURLToPath(new URL("./queue_phase_subreaper.py", import.meta.url));
const fake = response => `import socket, sys, time
channel = socket.socket(fileno=3)
token = channel.recv(32)
sys.stdin.buffer.read(32)
print('{"api":"http://127.0.0.1:1/"}', flush=True)
channel.sendall(${response})
time.sleep(30)`;

for (const [name, response] of [["mismatched", "bytes(32)"], ["duplicate", "token + token"]])
test(`a ${name} private event refuses and drains its held child`, {skip: process.platform !== "linux", timeout: 10000}, async () => {
  const python = realpathSync("/usr/bin/python3");
  const digest = createHash("sha256").update(readFileSync(python)).digest("hex");
  const proc = spawn(python, [wrapper, "crash", python, digest, "-c", fake(response), "one", "two"],
    {stdio: ["pipe", "pipe", "pipe", "pipe"]});
  let error = "", messages = Buffer.alloc(0);
  proc.stdin.on("error", () => {});
  proc.stdio[3].on("error", () => {});
  proc.stderr.on("data", b => error += b);
  proc.stdio[3].on("data", b => messages = Buffer.concat([messages, b]));
  proc.stdio[3].write(Buffer.alloc(32, 7));
  proc.stdin.write(Buffer.alloc(32, 8));
  const [code, signal] = await once(proc, "close");
  assert.equal(code, 1);
  assert.equal(signal, null);
  assert.equal(messages.length, 0);
  assert.match(error, /fixtureCleanup=verified/);
});

for (const [name, command, expected] of [["authorized", "X", 0], ["unexpected", "K", 1]])
test(`resume ${name} close command drains the held tree`, {skip: process.platform !== "linux", timeout: 10000}, async () => {
  const python = realpathSync("/usr/bin/python3");
  const digest = createHash("sha256").update(readFileSync(python)).digest("hex");
  const script = `import sys
sys.stdin.buffer.read(64)
print('{"api":"http://127.0.0.1:1/"}', flush=True)
sys.stdin.buffer.read()`;
  const proc = spawn(python, [wrapper, "resume", python, digest, "-c", script, "one", "two"],
    {stdio: ["pipe", "pipe", "pipe", "pipe"]});
  const token = Buffer.alloc(32, 9);
  let error = "", messages = Buffer.alloc(0), sent = false;
  proc.stdin.on("error", () => {});
  proc.stdio[3].on("error", () => {});
  proc.stderr.on("data", b => error += b);
  proc.stdio[3].on("data", b => {
    messages = Buffer.concat([messages, b]);
    if (!sent && messages.length >= 33) {
      sent = true;
      proc.stdio[3].write(Buffer.concat([Buffer.from(command), token]));
    }
  });
  proc.stdio[3].write(token);
  proc.stdin.write(Buffer.alloc(64, 8));
  const [code, signal] = await once(proc, "close");
  assert.equal(code, expected);
  assert.equal(signal, null);
  assert(messages.subarray(0, 33).equals(Buffer.concat([Buffer.from("R"), token])));
  if (expected === 0) {
    assert(messages.equals(Buffer.concat([Buffer.from("R"), token, Buffer.from("D"), token])));
  } else {
    assert.equal(messages.length, 33);
    assert.match(error, /fixtureCleanup=verified/);
  }
});

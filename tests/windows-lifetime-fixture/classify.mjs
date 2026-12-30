import { createHmac, timingSafeEqual } from "node:crypto";

// These frames exist only on the fixture's private, invocation-bound pipes.
// Neither the frame nor its fields are suitable for diagnostics or evidence.
const header = Buffer.from("SLF1", "ascii");
const frameSize = 4 + 1 + 16 + 32 + 32;
const domain = Buffer.from("service-lasso/2746/frame/v1\0", "ascii");

function readFrame(frames, role, invocation, key) {
  if (!Array.isArray(frames) || frames.length !== 1) return null;
  const frame = frames[0];
  if (!Buffer.isBuffer(frame) || frame.length !== frameSize ||
      !timingSafeEqual(frame.subarray(0, 4), header) || frame[4] !== role ||
      !timingSafeEqual(frame.subarray(5, 21), invocation)) return null;
  const expected = createHmac("sha256", key).update(domain).update(frame.subarray(0, 53)).digest();
  const valid = timingSafeEqual(expected, frame.subarray(53));
  expected.fill(0);
  return valid ? frame.subarray(21, 53) : null;
}

// Deadlines, writer/process custody and cleanup are established by the native
// parent, not inferred from the contents of a frame. Unknown always refuses.
export function classifyObservation({ bootstrap, inspector, invocation, key, completed, beforeDeadline, custody, cleanup }) {
  if (!Buffer.isBuffer(key) || key.length !== 32 || !Buffer.isBuffer(invocation) || invocation.length !== 16 ||
      completed !== true || beforeDeadline !== true || custody !== true || cleanup !== true) return "unavailable";
  const left = readFrame(bootstrap, 1, invocation, key);
  const right = readFrame(inspector, 2, invocation, key);
  return left !== null && right !== null && timingSafeEqual(left, right) ? "match" : "unavailable";
}

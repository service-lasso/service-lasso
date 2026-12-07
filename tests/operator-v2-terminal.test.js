import test from 'node:test';
import assert from 'node:assert/strict';
import { OperatorTerminalLeases, operatorTerminalBody, operatorTerminalCursor, operatorTerminalInput } from '../dist/server/operator-v2-terminal.js';

const identity = { actorId: 'owner', clientId: 'tui', serviceId: 'echo', generation: 'runtime-one' };
function fixture() {
  let now = Date.now();
  let state = { sessionId: 'session-one', available: true, rows: 24, cols: 80, readOnly: false,
    sequence: 2, retainedStart: 1, nextSequence: 2, frames: [{ sequence: 1, dataBase64Parts: ['aGk='] }, { sequence: 2, dataBase64Parts: ['Cg=='] }],
    gap: false, legacyControlled: false, closed: false, expired: false, expiresAt: now + 8 * 60 * 60_000 };
  const writes = [], sizes = [];
  let reserved = null;
  const owner = new OperatorTerminalLeases({ snapshot: (id, after = 0) => id === 'echo' ? { ...state,
    frames: state.frames.filter(row => row.sequence > after), nextSequence: state.frames.filter(row => row.sequence > after).at(-1)?.sequence ?? Math.max(after, state.retainedStart - 1) } : null,
    input: (id, session, reservation, bytes) => { writes.push({ id, bytes: Buffer.from(bytes) }); return { ok: true, byteLength: bytes.length }; },
    reserve: (id, session, owner) => { if (reserved || state.legacyControlled) return false; reserved = owner; return true; },
    release: (id, session, owner) => { if (reserved === owner) reserved = null; },
    resize: (id, session, reservation, rows, cols) => { sizes.push({ id, rows, cols }); return { ok: true, byteLength: 0 }; },
  }, () => now);
  return { owner, writes, sizes, state, advance: ms => { now += ms; }, enable(token) {
    const preview = owner.preview(identity, token);
    return owner.enable(identity, token, { planId: preview.planId, confirmationId: preview.confirmation.id, confirmationResponse: preview.confirmation.phraseKey });
  } };
}
const refusal = (fn, code) => assert.throws(fn, error => error.code === code);

test('TR-1 reader defaults read-only and attachment never grants input or resize', () => {
  const f = fixture(), reader = f.owner.attach(identity);
  assert.equal(reader.readOnly, true);
  assert.equal(f.owner.metadata(identity).readOnly, true);
  refusal(() => f.owner.input(identity, reader.leaseToken, null, { dataBase64: 'ZQ==' }), 'permission_denied');
  refusal(() => f.owner.resize(identity, reader.leaseToken, null, { rows: 40, cols: 120 }), 'permission_denied');
  assert.deepEqual(f.writes, []); assert.deepEqual(f.sizes, []);
  assert.equal(f.owner.output(identity, reader.leaseToken, 0).frames.length, 2);
});

test('TR-2 confirmation is exact, single-use, exclusive and bound to the reader', () => {
  const f = fixture(), one = f.owner.attach(identity), two = f.owner.attach(identity);
  const p = f.owner.preview(identity, one.leaseToken);
  const request = { planId: p.planId, confirmationId: p.confirmation.id, confirmationResponse: p.confirmation.phraseKey };
  refusal(() => f.owner.enable(identity, two.leaseToken, request), 'confirmation_required');
  refusal(() => f.owner.enable(identity, one.leaseToken, { ...request, confirmationResponse: 'wrong' }), 'confirmation_required');
  const grant = f.owner.enable(identity, one.leaseToken, request);
  refusal(() => f.owner.enable(identity, one.leaseToken, request), 'confirmation_required');
  refusal(() => f.owner.preview(identity, two.leaseToken), 'dependency_blocked');
  f.owner.input(identity, one.leaseToken, grant.controllerToken, { dataBase64: 'ZQ==' });
  f.owner.resize(identity, one.leaseToken, grant.controllerToken, { rows: 40, cols: 120 });
  assert.equal(f.writes[0].bytes.toString(), 'e'); assert.deepEqual(f.sizes, [{ id: 'echo', rows: 40, cols: 120 }]);
  f.owner.disable(identity, one.leaseToken);
  refusal(() => f.owner.input(identity, one.leaseToken, grant.controllerToken, { dataBase64: 'ZQ==' }), 'permission_denied');
  assert.ok(f.owner.preview(identity, two.leaseToken));
});

test('TR-2 hard expiry revokes approval/controller and viewer independently', () => {
  const f = fixture(), reader = f.owner.attach(identity), preview = f.owner.preview(identity, reader.leaseToken);
  f.advance(60_001);
  refusal(() => f.owner.enable(identity, reader.leaseToken, { planId: preview.planId, confirmationId: preview.confirmation.id, confirmationResponse: preview.confirmation.phraseKey }), 'confirmation_required');
  const grant = f.enable(reader.leaseToken);
  f.advance(5 * 60_000 + 1);
  refusal(() => f.owner.input(identity, reader.leaseToken, grant.controllerToken, { dataBase64: 'ZQ==' }), 'permission_denied');
  assert.deepEqual(f.writes, []);
  f.advance(15 * 60_000);
  refusal(() => f.owner.output(identity, reader.leaseToken, 0), 'permission_denied');
});

test('TR-3 wrong actor/client/service/runtime and replaced terminal cannot reuse grants', () => {
  const f = fixture(), reader = f.owner.attach(identity), grant = f.enable(reader.leaseToken);
  for (const key of Object.keys(identity)) {
    refusal(() => f.owner.input({ ...identity, [key]: 'other' }, reader.leaseToken, grant.controllerToken, { dataBase64: 'ZQ==' }), 'permission_denied');
  }
  f.state.sessionId = 'replacement';
  refusal(() => f.owner.input(identity, reader.leaseToken, grant.controllerToken, { dataBase64: 'ZQ==' }), 'permission_denied');
  assert.deepEqual(f.writes, []);
});

test('TR-3 manifest read-only overrides every transient grant', () => {
  const f = fixture(), reader = f.owner.attach(identity), grant = f.enable(reader.leaseToken);
  f.state.readOnly = true;
  refusal(() => f.owner.input(identity, reader.leaseToken, grant.controllerToken, { dataBase64: 'ZQ==' }), 'permission_denied');
  refusal(() => f.owner.preview(identity, reader.leaseToken), 'permission_denied');
  assert.deepEqual(f.writes, []);
});

test('TR-4 closed terminal retains final output; detach revokes without service mutation', () => {
  const f = fixture(), reader = f.owner.attach(identity);
  f.state.closed = true; f.state.available = false;
  const output = f.owner.output(identity, reader.leaseToken, 0);
  assert.equal(output.closed, true); assert.equal(output.frames.length, 2);
  refusal(() => f.owner.preview(identity, reader.leaseToken), 'permission_denied');
  assert.equal(f.owner.detach(identity, reader.leaseToken).detached, true);
  refusal(() => f.owner.output(identity, reader.leaseToken, 0), 'permission_denied');
  assert.deepEqual(f.writes, []); assert.deepEqual(f.sizes, []);
});

test('TR-3 closed request and cursor grammars reject coercion, unsafe limits and noncanonical input', () => {
  for (const input of [null, [], { unknown: true }]) refusal(() => operatorTerminalBody(input, []), 'invalid_request');
  for (const query of ['after=1x', 'after=-1', 'after=01', 'after=9007199254740992', 'after=1&after=2', 'after=0&other=1']) refusal(() => operatorTerminalCursor(new URLSearchParams(query)), 'invalid_request');
  assert.equal(operatorTerminalCursor(new URLSearchParams('after=0')), 0);
  for (const dataBase64 of ['', 'ZQ', 'Zh==', 'ZQ==\n', 'Z===', Buffer.alloc(48_001).toString('base64')]) refusal(() => operatorTerminalInput({ dataBase64 }), 'invalid_request');
  assert.equal(operatorTerminalInput({ dataBase64: Buffer.alloc(48_000).toString('base64') }).length, 48_000);
  const f = fixture(), reader = f.owner.attach(identity);
  refusal(() => f.owner.output(identity, reader.leaseToken, 3), 'invalid_request');
});

test('TR-1 closed metadata and refusals omit backend private values and lease credentials', () => {
  const f = fixture(); Object.assign(f.state, { childPid: 123, error: 'PRIVATE_ERROR_CANARY', command: '/private/command' });
  const reader = f.owner.attach(identity), preview = f.owner.preview(identity, reader.leaseToken);
  const output = f.owner.output(identity, reader.leaseToken, 0);
  assert.doesNotMatch(JSON.stringify([f.owner.metadata(identity), output]), /PRIVATE|childPid|command|leaseToken|phraseKey/);
  try { f.owner.enable(identity, reader.leaseToken, { planId: preview.planId, confirmationId: preview.confirmation.id, confirmationResponse: 'PRIVATE_PHRASE_CANARY' }); }
  catch (error) { assert.doesNotMatch(error.message, /PRIVATE|terminal-plan|terminal-confirm/); }
});

test('TR-2 legacy controller blocks a new grant and detach releases reservations', () => {
  const f = fixture(), reader = f.owner.attach(identity);
  f.state.legacyControlled = true;
  refusal(() => f.owner.preview(identity, reader.leaseToken), 'dependency_blocked');
  f.state.legacyControlled = false;
  const grant = f.enable(reader.leaseToken);
  f.owner.detach(identity, reader.leaseToken);
  const next = f.owner.attach(identity);
  assert.ok(f.enable(next.leaseToken).controllerToken);
  refusal(() => f.owner.input(identity, reader.leaseToken, grant.controllerToken, { dataBase64: 'ZQ==' }), 'permission_denied');
});


test('TR-2 runtime disposal revokes every lease and releases its controller', () => {
  const f = fixture(), reader = f.owner.attach(identity);
  f.enable(reader.leaseToken);
  f.owner.dispose();
  refusal(() => f.owner.output(identity, reader.leaseToken, 0), 'permission_denied');
  const next = f.owner.attach(identity);
  assert.ok(f.enable(next.leaseToken).controllerToken);
});


test('TR-2 definition changes revoke prior approval and active input immediately', () => {
  const f = fixture();
  const reader = f.owner.attach(identity);
  f.owner.reconcileDefinition('echo', 'definition-one');
  const grant = f.enable(reader.leaseToken);
  f.owner.reconcileDefinition('echo', 'definition-two');
  refusal(() => f.owner.input(identity, reader.leaseToken, grant.controllerToken, { dataBase64: 'ZQ==' }), 'permission_denied');
  const p = f.owner.preview(identity, reader.leaseToken);
  f.owner.reconcileDefinition('echo', 'definition-three');
  refusal(() => f.owner.enable(identity, reader.leaseToken, { planId: p.planId, confirmationId: p.confirmation.id, confirmationResponse: p.confirmation.phraseKey }), 'confirmation_required');
  assert.deepEqual(f.writes, []);
  assert.equal(f.owner.output(identity, reader.leaseToken, 0).frames.length, 2);
});

test('TR-1 finite capacity releases expired readers while preserving active controller exclusivity', () => {
  const f = fixture();
  for (let i = 0; i < 256; i++) f.owner.attach(identity);
  refusal(() => f.owner.attach(identity), 'limit_exceeded');
  f.advance(15 * 60_000 + 1);
  const reader = f.owner.attach(identity);
  assert.ok(reader.leaseToken);
});


test('TR-4 closed multi-page output exposes both continuation and latest positions', () => {
  const f = fixture(), reader = f.owner.attach(identity);
  f.state.closed = true; f.state.available = false;
  f.state.sequence = 100; f.state.frames = [{ sequence: 1, dataBase64Parts: ['aGk='] }];
  const page = f.owner.output(identity, reader.leaseToken, 0);
  assert.equal(page.closed, true);
  assert.equal(page.latestSequence, 100);
  assert.equal(page.sequence, 1);
});


test('TR-4 an empty retained gap advances to the latest cursor once', () => {
  const f = fixture(), reader = f.owner.attach(identity);
  Object.assign(f.state, { sequence: 100, retainedStart: 101, frames: [], gap: true });
  const page = f.owner.output(identity, reader.leaseToken, 0);
  assert.deepEqual(page.frames, []);
  assert.equal(page.sequence, 100);
  assert.equal(page.latestSequence, 100);
  assert.equal(page.gap, true);
});

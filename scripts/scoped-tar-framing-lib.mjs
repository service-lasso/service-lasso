import { Header, Pax, types } from "tar";

const metadataTypes = new Set(["ExtendedHeader", "OldExtendedHeader", "GlobalExtendedHeader", "NextFileHasLongPath", "OldGnuLongPath", "NextFileHasLongLinkpath"]);
const zero = bytes => bytes.every(byte => byte === 0);

// AC-7G.scoped-tar-parser.R2. Validate original physical framing, not a parser's
// end event. Use the locked public metadata decoder for effective payload sizes;
// the actual readers still enforce semantic inventory; R5 preserves strict
// header predicates while replacing mutable Parser dispatch.
export function assertScopedTarFraming(bytes) {
  const fail = () => { throw new Error("scoped TAR original framing/EOF differs"); };
  if (!Buffer.isBuffer(bytes) || bytes.length < 1024 || bytes.length > 512 * 1024 * 1024 || bytes.length % 512 !== 0) fail();
  let offset = 0, count = 0, extended, globalExtended;
  const ordinaryEntries = [];
  while (offset < bytes.length) {
    const block = bytes.subarray(offset, offset + 512);
    if (zero(block)) {
      if (extended || bytes.length - offset < 1024 || !zero(bytes.subarray(offset))) fail();
      return ordinaryEntries;
    }
    if (++count > 100_000) fail();
    const header = scopedHeader(bytes, offset, extended, globalExtended);
    if (!header.cksumValid || !header.path || (/^(Symbolic)?Link$/u.test(header.type) ? !header.linkpath : !/^(Global)?ExtendedHeader$/u.test(header.type) && header.linkpath) || !Number.isSafeInteger(header.size) || header.size < 0 || header.size > 256 * 1024 * 1024) fail();
    const bodyStart = offset + 512;
    const next = bodyStart + Math.ceil(header.size / 512) * 512;
    if (next > bytes.length) fail();
    if (metadataTypes.has(header.type)) {
      // Header excludes pending PAX fields from intermediary metadata. ReadEntry
      // reapplies them to .size, so Parser's limit alone is not physical authority.
      if (header.size > 1024 * 1024) throw new Error("scoped TAR ignored member/metadata physical byte budget differs");
      if (header.size > 0) {
        const body = bytes.subarray(bodyStart, bodyStart + header.size).toString("utf8");
        if (header.type === "GlobalExtendedHeader") globalExtended = Pax.parse(body, globalExtended, true);
        else if (["ExtendedHeader", "OldExtendedHeader"].includes(header.type)) extended = Pax.parse(body, extended, false);
        else {
          extended ??= Object.create(null);
          extended[header.type === "NextFileHasLongLinkpath" ? "linkpath" : "path"] = body.replace(/\0.*/su, "");
        }
      }
    } else {
      // Header excludes global path/linkpath; ReadEntry instead reapplies a
      // global linkpath after local fields. Retain scoped local-or-raw authority
      // directly, including Header's type and directory zero-size semantics.
      ordinaryEntries.push({ type: header.type, size: header.size, path: extended?.path ?? header.path, linkpath: extended?.linkpath ?? header.linkpath, header, extended: extended ? { ...extended } : undefined, globalExtended: globalExtended ? { ...globalExtended } : undefined, bodyStart, bodyEnd: next });
      extended = undefined;
    }
    offset = next;
  }
  fail();
}

// #2051 (tar 8): tar 8 changed how pending PAX/GNU state is applied. A global header no
// longer sets size, extended state applies to every non-metadata type, and ReadEntry is
// a pull-based Response-like object instead of a writable stream. The scoped readers
// must keep the exact #1562 interpretation they were qualified against, not drift with
// a library upgrade. So the effective header and emitted entry fields are decoded here
// explicitly, using the same rules the qualified tar 7.5.22 readers used. tar 8 is still
// the authority for the raw block checksum (Header.cksumValid) and the PAX record
// grammar (Pax.parse), and its stricter decoders can only reject more.
const decodeField = (bytes, offset, size) => bytes.subarray(offset, offset + size).toString("utf8").replace(/\0.*/su, "");
const nonNegative = value => value === undefined || value === null || Number(value) < 0 ? undefined : value;
const knownEntryTypes = new Set(["File", "OldFile", "Link", "SymbolicLink", "CharacterDevice", "BlockDevice", "Directory", "FIFO", "ContiguousFile", "GNUDumpDir"]);

function decodeSizeField(bytes, offset) {
  // Base-256 sizes only encode values far above the 256 MiB member budget.
  if (bytes[offset + 124] & 0x80) return Number.POSITIVE_INFINITY;
  const parsed = parseInt(decodeField(bytes, offset + 124, 12).trim(), 8);
  return Number.isNaN(parsed) ? undefined : parsed;
}

// Effective header: pending local/global state applies only to ordinary file-system
// types; for those, local size wins over global size, and global path/linkpath never
// apply. linkpath stays the raw header field, and a trailing-slash file is a directory
// with zero size.
export function scopedHeader(bytes, offset, extended, globalExtended) {
  const raw = new Header(bytes, offset);
  const code = decodeField(bytes, offset + 156, 1);
  const ordinary = types.normalFsTypes.has(code);
  const ex = ordinary ? extended : undefined, gex = ordinary ? globalExtended : undefined;
  let path = ex?.path ?? decodeField(bytes, offset, 100);
  let size = nonNegative(ex?.size ?? gex?.size ?? decodeSizeField(bytes, offset));
  if (nonNegative(gex?.size) !== undefined) size = gex.size;
  if (nonNegative(ex?.size) !== undefined) size = ex.size;
  let typeCode = types.isCode(code) ? (code || "0") : "Unsupported";
  if (typeCode === "0" && path.slice(-1) === "/") typeCode = "5";
  if (typeCode === "5") size = 0;
  if (bytes.subarray(offset + 257, offset + 265).toString("latin1") === "ustar\u000000") {
    if (bytes[offset + 475] !== 0) path = `${decodeField(bytes, offset + 345, 155)}/${path}`;
    else {
      const prefix = decodeField(bytes, offset + 345, 130);
      if (prefix) path = `${prefix}/${path}`;
    }
  }
  return Object.freeze({
    cksumValid: raw.cksumValid === true,
    type: typeCode === "Unsupported" ? typeCode : types.name.get(typeCode),
    path,
    size,
    linkpath: decodeField(bytes, offset + 157, 100),
  });
}

// R5: physical dispatch belongs to the complete framing pass. The emitted entry gets
// the same Header/local/global state and exact original body span. Its emitted fields
// follow the qualified reader: local then global state is reapplied after the header
// (global never sets path), so a misleading global linkpath or size stays visible to
// the identity checks. The body is exactly header.size bytes, and the padded span must
// end on the block boundary (no framing/body remainder).
export async function readScopedTarEntries(bytes, ordinaryEntries, onReadEntry, onIgnoredEntry) {
  for (const authority of ordinaryEntries) {
    const header = authority.header;
    const remain = header.size ?? 0;
    const span = bytes.subarray(authority.bodyStart, authority.bodyEnd);
    if (!Number.isSafeInteger(remain) || remain < 0 || 512 * Math.ceil(remain / 512) !== span.length) {
      throw new Error("scoped TAR observed framing/body remainder differs");
    }
    const view = scopedEntryView(header, authority.extended, authority.globalExtended);
    if (view.ignore || view.meta) onIgnoredEntry(view);
    else onReadEntry(view);
    if (!view.ignore && remain > 0) view.emit("data", Buffer.from(span.subarray(0, remain)));
    view.emit("end");
  }
}

function scopedEntryView(header, extended, globalExtended) {
  if (!header.path) throw new Error("scoped TAR entry path missing");
  const listeners = { data: [], end: [] };
  const view = {
    header,
    type: header.type,
    path: header.path,
    size: header.size ?? 0,
    linkpath: header.linkpath ? header.linkpath : undefined,
    ignore: !knownEntryTypes.has(header.type) && !metadataTypes.has(header.type),
    meta: metadataTypes.has(header.type),
    on(event, listener) {
      if (!Object.hasOwn(listeners, event)) throw new Error(`scoped TAR entry event ${event} is unsupported`);
      listeners[event].push(listener);
      return view;
    },
    resume() { return view; },
    emit(event, value) { for (const listener of listeners[event]) listener(value); },
  };
  for (const [state, global] of [[extended, false], [globalExtended, true]]) {
    if (!state) continue;
    for (const key of ["path", "linkpath", "size"]) {
      const value = state[key];
      if (value === null || value === undefined || (key === "path" && global)) continue;
      view[key] = value;
    }
  }
  return view;
}

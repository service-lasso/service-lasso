import path from "node:path";
import { open } from "node:fs/promises";

export type ExecutableFormat = "mach-o" | "elf" | "pe" | "unknown";

export interface ExecutableArchitecture {
  format: ExecutableFormat;
  /** Node-style architecture names (x64, arm64, ia32, arm), or "unknown:<code>" for an unrecognised CPU. */
  archs: string[];
}

const UNKNOWN: ExecutableArchitecture = { format: "unknown", archs: [] };
const MACHO_CPU: Record<number, string> = { 0x01000007: "x64", 0x0100000c: "arm64", 0x07: "ia32", 0x0c: "arm" };
const ELF_MACHINE: Record<number, string> = { 0x3e: "x64", 0xb7: "arm64", 0x03: "ia32", 0x28: "arm" };
const PE_MACHINE: Record<number, string> = { 0x8664: "x64", 0xaa64: "arm64", 0x014c: "ia32", 0x01c4: "arm" };
const FORMAT_PLATFORM: Record<Exclude<ExecutableFormat, "unknown">, string> = { "mach-o": "darwin", elf: "linux", pe: "win32" };

const named = (table: Record<number, string>, code: number): string => table[code] ?? `unknown:0x${code.toString(16)}`;

/** Reads executable headers only. Scripts and unrecognised files report format "unknown". */
export function detectExecutableArchitecture(header: Buffer): ExecutableArchitecture {
  if (header.length < 8) return UNKNOWN;
  const magicBE = header.readUInt32BE(0);
  const magicLE = header.readUInt32LE(0);
  if (magicLE === 0xfeedfacf || magicLE === 0xfeedface) {
    return { format: "mach-o", archs: [named(MACHO_CPU, header.readUInt32LE(4))] };
  }
  if (magicBE === 0xfeedfacf || magicBE === 0xfeedface) {
    return { format: "mach-o", archs: [named(MACHO_CPU, header.readUInt32BE(4))] };
  }
  if (magicBE === 0xcafebabe || magicBE === 0xcafebabf) {
    const count = header.readUInt32BE(4);
    // Java class files share 0xcafebabe; their "count" is a large version number.
    if (count === 0 || count > 32) return UNKNOWN;
    const entrySize = magicBE === 0xcafebabf ? 32 : 20;
    const archs: string[] = [];
    for (let index = 0; index < count; index += 1) {
      const offset = 8 + index * entrySize;
      if (offset + 4 > header.length) break;
      archs.push(named(MACHO_CPU, header.readUInt32BE(offset)));
    }
    return archs.length > 0 ? { format: "mach-o", archs } : UNKNOWN;
  }
  if (header[0] === 0x7f && header[1] === 0x45 && header[2] === 0x4c && header[3] === 0x46) {
    if (header.length < 20) return UNKNOWN;
    const machine = header[5] === 2 ? header.readUInt16BE(18) : header.readUInt16LE(18);
    return { format: "elf", archs: [named(ELF_MACHINE, machine)] };
  }
  if (header[0] === 0x4d && header[1] === 0x5a && header.length >= 0x40) {
    const peOffset = header.readUInt32LE(0x3c);
    if (peOffset + 6 > header.length || header.readUInt32LE(peOffset) !== 0x00004550) return UNKNOWN;
    return { format: "pe", archs: [named(PE_MACHINE, header.readUInt16LE(peOffset + 4))] };
  }
  return UNKNOWN;
}

/**
 * Null when the host can run the executable, or a reason when it cannot. Unknown formats (scripts,
 * wrappers) are never blocked. darwin-arm64 and win32-arm64 run x64 code via Rosetta 2 / emulation.
 */
export function executableArchitectureMismatch(
  detected: ExecutableArchitecture,
  hostPlatform: string = process.platform,
  hostArch: string = process.arch,
): string | null {
  if (detected.format === "unknown") return null;
  const expectedPlatform = FORMAT_PLATFORM[detected.format];
  const describe = `${detected.format} ${detected.archs.join("+") || "unknown"}`;
  if (expectedPlatform !== hostPlatform) {
    return `executable is ${describe}, which a ${hostPlatform}-${hostArch} host cannot run`;
  }
  const runnable = new Set([hostArch]);
  if ((hostPlatform === "darwin" || hostPlatform === "win32") && hostArch === "arm64") runnable.add("x64");
  if (hostArch === "x64" && hostPlatform !== "darwin") runnable.add("ia32");
  if (detected.archs.some((arch) => runnable.has(arch))) return null;
  return `executable is ${describe}, which a ${hostPlatform}-${hostArch} host cannot run`;
}

export async function readExecutableArchitecture(filePath: string): Promise<ExecutableArchitecture> {
  let handle;
  try {
    handle = await open(filePath, "r");
    const buffer = Buffer.alloc(4096);
    const { bytesRead } = await handle.read(buffer, 0, buffer.length, 0);
    return detectExecutableArchitecture(buffer.subarray(0, bytesRead));
  } catch {
    return UNKNOWN;
  } finally {
    await handle?.close();
  }
}

/** Checks a contained artifact command ("./bin/x" style). Bare PATH commands are not inspected. */
export async function artifactCommandArchitectureMismatch(
  extractedPath: string | null | undefined,
  command: string | null | undefined,
  hostPlatform: string = process.platform,
  hostArch: string = process.arch,
): Promise<string | null> {
  if (!extractedPath || !command) return null;
  if (!command.startsWith("./") && !command.startsWith(".\\")) return null;
  const commandPath = path.resolve(extractedPath, command.replaceAll("\\", "/"));
  const relativePath = path.relative(extractedPath, commandPath);
  if (!relativePath || relativePath.startsWith("..") || path.isAbsolute(relativePath)) return null;
  const mismatch = executableArchitectureMismatch(await readExecutableArchitecture(commandPath), hostPlatform, hostArch);
  return mismatch ? `artifact command ${command}: ${mismatch}` : null;
}

/** EBADARCH (macOS errno 86) and ENOEXEC surface as opaque spawn errors; make them actionable. */
export function describeSpawnError(error: unknown, hostPlatform: string = process.platform, hostArch: string = process.arch): string {
  const message = error instanceof Error ? error.message : String(error);
  const errno = typeof (error as { errno?: unknown })?.errno === "number" ? (error as { errno: number }).errno : null;
  const code = typeof (error as { code?: unknown })?.code === "string" ? (error as { code: string }).code : "";
  if (errno === -86 || code === "EBADARCH" || /Unknown system error -86\b/.test(message)) {
    return `${message} (EBADARCH: the executable's CPU architecture is not runnable on this ${hostPlatform}-${hostArch} host; the service artifact needs a ${hostPlatform}-${hostArch} build)`;
  }
  if (code === "ENOEXEC" || errno === -8) {
    return `${message} (ENOEXEC: the executable format is not runnable on this ${hostPlatform}-${hostArch} host)`;
  }
  return message;
}

import { validateServiceId } from "../discovery/validateManifest.js";
import type { IncomingMessage } from "node:http";

export const OPERATOR_TERMINAL_VIEWER_HEADER = "x-service-lasso-terminal-viewer";
export const OPERATOR_TERMINAL_CONTROLLER_HEADER = "x-service-lasso-terminal-controller";

/** Transport metadata for this exact local v2 contract; never proxy identity. */
export function permitsLocalOperatorTerminalHeader(request: Pick<IncomingMessage, "method" | "url">, name: string): boolean {
  if (name !== OPERATOR_TERMINAL_VIEWER_HEADER && name !== OPERATOR_TERMINAL_CONTROLLER_HEADER) return false;
  if (!request.url || request.url.includes("#") || (request.method === "POST" && request.url.includes("?"))) return false;
  const target = request.url.split("?", 1)[0];
  if (!target) return false;
  const match = /^\/api\/operator\/v2\/services\/([^/]+)\/terminal\/(output|input\/preview|input\/enable|input\/disable|input|resize|detach)$/u.exec(target);
  if (!match) return false;
  try { validateServiceId(decodeURIComponent(match[1]!), "operator-terminal-header"); } catch { return false; }
  const operation = match[2]!;
  if (operation === "output") return request.method === "GET" && name === OPERATOR_TERMINAL_VIEWER_HEADER;
  if (request.method !== "POST") return false;
  return name === OPERATOR_TERMINAL_VIEWER_HEADER || operation === "input" || operation === "resize";
}

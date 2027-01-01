"""Exact-match instrumentation of an isolated pinned source copy only."""
from pathlib import Path

HELPER = '''
async function observe2797<T>(stage: string, operation: () => Promise<T>): Promise<T> {
  try {
    const value = await operation();
    try { process.stderr.write(`DIAG2797:${stage}:passed:none\\n`); } catch {}
    return value;
  } catch (error) {
    let code: unknown;
    try { code = (error && typeof error === "object" && "code" in error) ? (error as {code?: unknown}).code : undefined; } catch {}
    const category = typeof code === "string" && ["EACCES", "EPERM", "ENOENT", "EEXIST", "EBUSY", "EINVAL", "ENOSPC"].includes(code) ? code : "other";
    try { process.stderr.write(`DIAG2797:${stage}:failed:${category}\\n`); } catch {}
    throw error;
  }
}
'''


def replace_once(text, before, after):
    if text.count(before) != 1:
        raise ValueError('unexpected pinned source')
    return text.replace(before, after, 1)


def instrument(root: Path):
    editor = root / 'src/runtime/operator/service-config-editor.ts'
    server = root / 'src/server/index.ts'
    source = editor.read_text(encoding='utf-8')
    source = replace_once(source, 'export async function saveServiceConfigDocument(', HELPER + '\nexport async function saveServiceConfigDocument(')
    replacements = [
        ('await mkdir(path.dirname(revisionPath), { recursive: true });', 'await observe2797("backup-directory", () => mkdir(path.dirname(revisionPath), { recursive: true }));'),
        ('await writeFile(revisionPath, previousContent, "utf8");', 'await observe2797("backup-content", () => writeFile(revisionPath, previousContent, "utf8"));'),
        ('await writeFile(\n    metadataPathForRevision(revisionPath),\n    JSON.stringify({ ...revision, content: undefined }, null, 2),\n    "utf8",\n  );', 'await observe2797("backup-metadata", () => writeFile(\n    metadataPathForRevision(revisionPath),\n    JSON.stringify({ ...revision, content: undefined }, null, 2),\n    "utf8",\n  ));'),
        ('await writeFile(tempPath, normalizedContent, "utf8");', 'await observe2797("temporary-content", () => writeFile(tempPath, normalizedContent, "utf8"));'),
        ('await rename(tempPath, service.manifestPath);', 'await observe2797("rename", () => rename(tempPath, service.manifestPath));'),
    ]
    for before, after in replacements:
        source = replace_once(source, before, after)
    editor.write_text(source, encoding='utf-8', newline='')
    source = server.read_text(encoding='utf-8')
    start = source.index('    if (request.method === "PUT" && pathParts.length === 4 && pathParts[3] === "config") {')
    end = source.index('    if (request.method === "GET" && pathParts.length === 5 && pathParts[3] === "config"', start)
    part = source[start:end]
    part = replace_once(part, '      let requestBody: unknown;', HELPER + '\n      try { process.stderr.write("DIAG2797:request-entry:passed:none\\n"); } catch {}\n      let requestBody: unknown;')
    part = part.replace('        await appendAuditEvent({', '        await observe2797("audit-success", async () => appendAuditEvent({', 1)
    part = replace_once(part, '        });\n        writeJson(response, 200, result);', '        }));\n        writeJson(response, 200, result);\n        try { process.stderr.write("DIAG2797:response:passed:none\\n"); } catch {}')
    part = replace_once(part, '        await appendAuditEvent({', '        await observe2797("audit-failure", async () => appendAuditEvent({')
    part = replace_once(part, '        });\n        throw error;', '        }));\n        throw error;')
    server.write_text(source[:start] + part + source[end:], encoding='utf-8', newline='')

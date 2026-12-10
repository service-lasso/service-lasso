// Download an uploaded Actions artifact archive. The artifact API can return a
// transient HTTP 404/5xx for a just-finalized artifact (#2118), so the archive
// request is retried with bounded backoff. Callers still verify the archive
// digest, identity and contents; nothing here relaxes those checks.
export async function downloadArtifactZip(api, artifactId, options = {}) {
  const attempts = options.attempts ?? 8;
  const baseDelayMs = options.baseDelayMs ?? 2_000;
  const maxDelayMs = options.maxDelayMs ?? 15_000;
  const sleep = options.sleep ?? ((ms) => new Promise((resolve) => setTimeout(resolve, ms)));
  let lastError;
  for (let attempt = 0; attempt < attempts; attempt += 1) {
    try {
      const response = await api(`/actions/artifacts/${artifactId}/zip`);
      return Buffer.from(await response.arrayBuffer());
    } catch (error) {
      lastError = error;
      if (attempt + 1 < attempts) await sleep(Math.min(maxDelayMs, baseDelayMs * 2 ** attempt));
    }
  }
  throw lastError;
}

const nativeCustodySuites = new Set([
  "tests/private-first-custody-v3.test.js",
  "tests/packaged-admin-lifecycle-first-custody-execution.test.js",
  "tests/hard-crash-fixture-custody.test.js",
]);

export function selectIsolatedTestFiles(files, platform) {
  const selected = [];
  const excluded = [];
  const nativeQualificationHost = platform === "linux" || platform === "win32";

  for (const file of files) {
    if (!nativeQualificationHost && nativeCustodySuites.has(file.replaceAll("\\", "/"))) {
      excluded.push({ file, reason: "Native custody qualification requires Linux or Windows." });
    } else {
      selected.push(file);
    }
  }

  return { selected, excluded };
}

// Test gate only, kept outside the F25 witness helper (whose source guard forbids environment reads).
// The witness helper's fixed recipes stay the sole executables ever run. A developer machine without
// the fixed PowerShell 7 parser, or a platform with no fixed recipe (macOS), skips the parser-backed
// F25 tests with this reason instead of failing as infrastructure. Under CI on win32/linux a missing
// parser is still a hard failure.
import { existsSync } from 'node:fs';

const FIXED_PWSH = { win32: 'C:/Program Files/PowerShell/7/pwsh.exe', linux: '/opt/microsoft/powershell/7/pwsh' };

export const f25PowerShellParserSkip = (() => {
  const fixed = FIXED_PWSH[process.platform];
  if (!fixed) return `F25 actual PowerShell parser has no fixed recipe for ${process.platform} (win32/linux only)`;
  if (existsSync(fixed) || process.env.CI) return false;
  return `F25 actual PowerShell parser not installed at fixed path ${fixed}`;
})();

// Test gates for PowerShell-backed tests. They never choose a different executable; they only
// skip, with a reason, when the executable the test is pinned to is absent on a developer
// machine. Under CI a missing PowerShell remains a hard failure.
import { existsSync } from 'node:fs';
import { spawnSync } from 'node:child_process';

export function powerShellOnPathSkip(command) {
  if (process.env.CI) return false;
  const probe = spawnSync(command, ['-NoProfile', '-NonInteractive', '-Command', 'exit 0'], { encoding: 'utf8', timeout: 30_000 });
  return probe.status === 0 ? false : `PowerShell (${command}) is not available on PATH`;
}

export function fixedPowerShellSkip(fixedByPlatform) {
  const fixed = fixedByPlatform[process.platform];
  if (!fixed) return `no fixed PowerShell recipe for ${process.platform}`;
  if (existsSync(fixed) || process.env.CI) return false;
  return `PowerShell not installed at fixed path ${fixed}`;
}

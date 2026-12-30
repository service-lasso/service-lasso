$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { throw 'fixture_windows_required' }

$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$owned = Join-Path ([IO.Path]::GetTempPath()) ('lasso-2746-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($owned) | Out-Null
$completed = $false
$provenance = $null
$script:retainedOwners = [Collections.Generic.List[object]]::new()

function Invoke-ClosedTool([string]$File, [string[]]$Arguments, $Environment, [int]$TimeoutMilliseconds, [bool]$AllowClosedFailure = $false) {
  $start = [Diagnostics.ProcessStartInfo]::new()
  $start.FileName = $File
  $start.WorkingDirectory = $owned
  $start.UseShellExecute = $false
  $start.CreateNoWindow = $true
  $start.RedirectStandardOutput = $true
  $start.RedirectStandardError = $true
  foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
  if ($null -ne $Environment) {
    $start.Environment.Clear()
    foreach ($entry in $Environment.GetEnumerator()) { $start.Environment[$entry.Key] = [string]$entry.Value }
  }
  $process = [Diagnostics.Process]::new()
  $process.StartInfo = $start
  $retained = $false
  try {
    if (-not $process.Start()) { throw 'fixture_tool_start_failed' }
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    $timely = $process.WaitForExit($TimeoutMilliseconds)
    if (-not $timely) {
      $script:retainedOwners.Add($process)
      $retained = $true
      throw 'fixture_tool_timeout_custody_uncertain'
    }
    $drain = [Threading.Tasks.Task]::WhenAll(@($stdout, $stderr))
    if (-not $drain.Wait(5000)) {
      $script:retainedOwners.Add($process)
      $retained = $true
      throw 'fixture_tool_streams_custody_uncertain'
    }
    $out = $stdout.GetAwaiter().GetResult()
    $null = $stderr.GetAwaiter().GetResult()
    if (-not $timely -or $process.ExitCode -ne 0) {
      if ($AllowClosedFailure -and $out.Trim() -cmatch '^forced=unavailable;phase=[0-5];cleanup=(?:complete|uncertain)$') { throw $out.Trim() }
      throw 'fixture_tool_failed'
    }
    return $out.Trim()
  } finally { if (-not $retained) { $process.Dispose() } }
}

try {
  # These existing verifiers establish the shipped inputs and the compiler
  # recipes before any fixture-only source is generated or compiled.
  $initial = (& (Join-Path $repo 'scripts/verify-windows-managed-launcher-bootstrap.ps1') -InitializeOnly | Out-String | ConvertFrom-Json)
  if ($initial.result -ne 'initialized_only') { throw 'fixture_toolchain_initialization_failed' }
  $environmentPath = Join-Path $initial.retainedRoot 'PRIVATE-initialized-environment.json'
  $environment = Get-Content -LiteralPath $environmentPath -Raw | ConvertFrom-Json -AsHashtable
  $cl = Join-Path $environment.VCToolsInstallDir 'bin/Hostx64/x64/cl.exe'
  $sourcePath = Join-Path $repo 'src/runtime/execution/windows-managed-launcher-native-bootstrap.c'
  $managedPath = Join-Path $repo 'src/runtime/execution/windows-managed-launcher-managed.exe'
  $expected = Get-Content -LiteralPath (Join-Path $repo 'src/runtime/execution/windows-managed-launcher-native.provenance.json') -Raw | ConvertFrom-Json
  $before = @(Get-ChildItem -LiteralPath ([IO.Path]::GetTempPath()) -Directory -Filter 'service-lasso-native-bootstrap-*' | ForEach-Object Name)
  try {
    $bootstrapProof = (& (Join-Path $repo 'scripts/verify-windows-managed-launcher-bootstrap.ps1') -InitializedEnvironmentPath $environmentPath | Out-String | ConvertFrom-Json)
  } catch {
    $after = @(Get-ChildItem -LiteralPath ([IO.Path]::GetTempPath()) -Directory -Filter 'service-lasso-native-bootstrap-*' | Where-Object { $_.Name -notin $before })
    $compiledHash = 'unavailable'
    if ($after.Count -eq 1) {
      $compiled = Join-Path $after[0].FullName 'windows-managed-launcher-native.exe'
      if ([IO.File]::Exists($compiled)) {
        [byte[]]$bytes = [IO.File]::ReadAllBytes($compiled)
        if ($bytes.Length -ge 512) {
          $pe = [BitConverter]::ToInt32($bytes, 0x3c)
          if ($pe -ge 0x40 -and $pe + 12 -le $bytes.Length -and $bytes[$pe] -eq 0x50 -and $bytes[$pe + 1] -eq 0x45) {
            [Array]::Clear($bytes, $pe + 8, 4)
            $sha = [Security.Cryptography.SHA256]::Create()
            try { $compiledHash = [Convert]::ToHexString($sha.ComputeHash($bytes)).ToLowerInvariant() } finally { $sha.Dispose() }
          }
        }
      }
    }
    [ordered]@{
      phase = 'bootstrap_reproduction_failed'
      sourceSha256 = (Get-FileHash -LiteralPath $sourcePath -Algorithm SHA256).Hash.ToLowerInvariant()
      expectedSourceSha256 = $expected.source.sha256
      managedSha256 = (Get-FileHash -LiteralPath $managedPath -Algorithm SHA256).Hash.ToLowerInvariant()
      expectedManagedSha256 = $expected.managedLauncher.sha256
      compiledNormalizedSha256 = $compiledHash
      expectedBinarySha256 = $expected.binary.sha256
      nativeCompilerSha256 = $(if ([IO.File]::Exists($cl)) { (Get-FileHash -LiteralPath $cl -Algorithm SHA256).Hash.ToLowerInvariant() } else { 'unavailable' })
      nativeCompilerVersion = $environment.VCToolsVersion
      windowsSdkVersion = $environment.WindowsSDKVersion
    } | ConvertTo-Json -Compress | Write-Output
    throw 'fixture_shipped_bootstrap_reproduction_failed'
  }
  if ($bootstrapProof.result -ne 'passed') { throw 'fixture_bootstrap_provenance_failed' }
  $inspectorProof = (& (Join-Path $repo 'scripts/verify-windows-process-inspector.ps1') | Out-String | ConvertFrom-Json)
  $managedProof = (& (Join-Path $repo 'scripts/verify-windows-process-inspector.ps1') -ManagedLauncherNative | Out-String | ConvertFrom-Json)
  if ($inspectorProof.result -ne 'passed' -or $managedProof.result -ne 'passed' -or
      $managedProof.binarySha256 -cne $bootstrapProof.managedLauncherSha256) { throw 'fixture_managed_provenance_failed' }
  $csc = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
  if (-not [IO.File]::Exists($cl) -or -not [IO.File]::Exists($csc)) { throw 'fixture_compiler_missing' }

  $node = (Get-Command node -ErrorAction Stop).Source
  $null = Invoke-ClosedTool $node @((Join-Path $PSScriptRoot 'generate.mjs'), $owned) $null 15000
  Copy-Item -LiteralPath (Join-Path $repo 'src/runtime/execution/windows-managed-launcher-managed.exe') -Destination (Join-Path $owned 'windows-managed-launcher-managed.exe')
  $nativeOptions = @('/nologo', '/TC', '/O2', '/GS', '/MT', '/W4')
  $bootstrapExe = Join-Path $owned 'bootstrap.exe'
  $parentExe = Join-Path $owned 'parent.exe'
  $inspectorExe = Join-Path $owned 'inspector.exe'
  $nativeVector = Join-Path $owned 'native-vector.exe'
  $managedVector = Join-Path $owned 'managed-vector.exe'
  $null = Invoke-ClosedTool $cl ($nativeOptions + @((Join-Path $owned 'bootstrap.c'), "/Fo:$owned/bootstrap.obj", "/Fe:$bootstrapExe", '/link', '/Brepro', 'bcrypt.lib')) $environment 60000
  $null = Invoke-ClosedTool $cl ($nativeOptions + @((Join-Path $PSScriptRoot 'parent.c'), "/Fo:$owned/parent.obj", "/Fe:$parentExe", '/link', '/Brepro', 'bcrypt.lib', 'crypt32.lib')) $environment 60000
  $null = Invoke-ClosedTool $cl ($nativeOptions + @((Join-Path $PSScriptRoot 'frame-vector.c'), "/Fo:$owned/vector.obj", "/Fe:$nativeVector", '/link', '/Brepro', 'bcrypt.lib')) $environment 60000
  $null = Invoke-ClosedTool $csc @('/nologo', '/target:exe', '/platform:anycpu', '/optimize+', '/define:WINDOWS_PROCESS_INSPECTOR_TEST', "/out:$inspectorExe", (Join-Path $owned 'inspector.cs'), (Join-Path $owned 'inspector-entry.cs'), (Join-Path $owned 'inspector-observer.cs'), (Join-Path $owned 'frame.cs'), (Join-Path $repo 'tests/windows-process-inspector-command-line-retry-harness.cs')) $null 60000
  $null = Invoke-ClosedTool $csc @('/nologo', '/target:exe', '/platform:anycpu', '/optimize+', "/out:$managedVector", (Join-Path $owned 'frame.cs'), (Join-Path $PSScriptRoot 'frame-vector.cs')) $null 60000
  $null = Invoke-ClosedTool $nativeVector @() $null 10000
  $null = Invoke-ClosedTool $managedVector @() $null 10000
  $result = Invoke-ClosedTool $parentExe @($bootstrapExe, $inspectorExe) $null 90000 $true
  if ($result -cnotmatch '^forced=match;natural=(?:match|unavailable);whitelist=passed;live_canaries=passed;descendant_environment=passed;slow=unavailable;cleanup=success$') { throw 'fixture_closed_result_invalid' }
  $provenance = [ordered]@{
    revision = $env:GITHUB_SHA
    bootstrapSourceSha256 = $bootstrapProof.sourceSha256
    bootstrapBinarySha256 = $bootstrapProof.binarySha256
    managedImageSha256 = $managedProof.binarySha256
    inspectorSourceSha256 = $inspectorProof.sourceSha256
    inspectorBinarySha256 = $inspectorProof.binarySha256
    generatedBootstrapSha256 = (Get-FileHash -LiteralPath (Join-Path $owned 'bootstrap.c') -Algorithm SHA256).Hash.ToLowerInvariant()
    generatedInspectorSha256 = (Get-FileHash -LiteralPath (Join-Path $owned 'inspector.cs') -Algorithm SHA256).Hash.ToLowerInvariant()
    nativeCompilerSha256 = (Get-FileHash -LiteralPath $cl -Algorithm SHA256).Hash.ToLowerInvariant()
    nativeCompilerVersion = $environment.VCToolsVersion
    windowsSdkVersion = $environment.WindowsSDKVersion
    managedCompilerSha256 = $inspectorProof.compilerSha256
    managedCompilerVersion = $inspectorProof.compilerFileVersion
  }
  $completed = $true
} finally {
  if ($completed) { [IO.Directory]::Delete($owned, $true) }
}
Write-Output ($provenance | ConvertTo-Json -Compress)
Write-Output $result

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { throw 'fixture_windows_required' }

$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$owned = Join-Path ([IO.Path]::GetTempPath()) ('lasso-2746-' + [Guid]::NewGuid().ToString('N'))
if ([IO.Directory]::Exists($owned) -or [IO.File]::Exists($owned)) { throw 'fixture_owned_directory_exists' }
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

function Get-ClosedPeDescription([byte[]]$Bytes) {
  if ($Bytes.Length -lt 512) { throw 'fixture_pe_description_failed' }
  $pe = [BitConverter]::ToInt32($Bytes, 0x3c)
  if ($pe -lt 0x40 -or $pe + 24 -gt $Bytes.Length -or $Bytes[$pe] -ne 0x50 -or $Bytes[$pe + 1] -ne 0x45) { throw 'fixture_pe_description_failed' }
  $count = [BitConverter]::ToUInt16($Bytes, $pe + 6)
  $optionalLength = [BitConverter]::ToUInt16($Bytes, $pe + 20)
  $optional = $pe + 24
  $table = $optional + $optionalLength
  if ($count -gt 32 -or $table + 40 * $count -gt $Bytes.Length -or $optionalLength -lt 168 -or [BitConverter]::ToUInt16($Bytes, $optional) -ne 0x20b) { throw 'fixture_pe_description_failed' }
  $sha = [Security.Cryptography.SHA256]::Create()
  $sections = [Collections.Generic.List[object]]::new()
  try {
    for ($index = 0; $index -lt $count; $index++) {
      $entry = $table + 40 * $index
      $name = [Text.Encoding]::ASCII.GetString($Bytes, $entry, 8).TrimEnd([char]0)
      if ($name -cnotin @('.text', '.rdata', '.data', '.pdata', '.rsrc', '.reloc')) { $name = 'other' }
      $size = [BitConverter]::ToUInt32($Bytes, $entry + 16)
      $offset = [BitConverter]::ToUInt32($Bytes, $entry + 20)
      if ([int64]$offset + $size -gt $Bytes.Length) { throw 'fixture_pe_description_failed' }
      $hash = [Convert]::ToHexString($sha.ComputeHash($Bytes, [int]$offset, [int]$size)).ToLowerInvariant()
      $sections.Add([pscustomobject]@{ section = $name; rawOffset = $offset; rawSize = $size; sha256 = $hash })
    }
  } finally { $sha.Dispose() }
  $debugRva = [BitConverter]::ToUInt32($Bytes, $optional + 160)
  $debugSize = [BitConverter]::ToUInt32($Bytes, $optional + 164)
  return [pscustomobject]@{
    length = $Bytes.Length
    peOffset = $pe
    sections = @($sections)
    debugDirectoryPresent = ($debugRva -ne 0 -and $debugSize -ne 0)
    containsAsciiDrivePathPattern = ([Text.Encoding]::ASCII.GetString($Bytes) -match '(?i)[a-z]:\\[^\x00\r\n]{2,}')
  }
}

function Get-ClosedFileIdentity([string]$Path) {
  if (-not [IO.File]::Exists($Path)) { return [pscustomobject]@{ available = $false } }
  return [pscustomobject]@{
    available = $true
    sha256 = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    fileVersion = (Get-Item -LiteralPath $Path).VersionInfo.FileVersion
  }
}

try {
  # These existing verifiers establish the shipped inputs and the compiler
  # recipes before any fixture-only source is generated or compiled.
  $initialTemp = Join-Path $owned 'initializer-temp'
  [IO.Directory]::CreateDirectory($initialTemp) | Out-Null
  $initialOriginalTemp = [Environment]::GetEnvironmentVariable('TEMP', [EnvironmentVariableTarget]::Process)
  $initialOriginalTmp = [Environment]::GetEnvironmentVariable('TMP', [EnvironmentVariableTarget]::Process)
  try {
    [Environment]::SetEnvironmentVariable('TEMP', $initialTemp, [EnvironmentVariableTarget]::Process)
    [Environment]::SetEnvironmentVariable('TMP', $initialTemp, [EnvironmentVariableTarget]::Process)
    $initial = (& (Join-Path $repo 'scripts/verify-windows-managed-launcher-bootstrap.ps1') -InitializeOnly | Out-String | ConvertFrom-Json)
  } finally {
    [Environment]::SetEnvironmentVariable('TEMP', $initialOriginalTemp, [EnvironmentVariableTarget]::Process)
    [Environment]::SetEnvironmentVariable('TMP', $initialOriginalTmp, [EnvironmentVariableTarget]::Process)
  }
  if ($initial.result -ne 'initialized_only') { throw 'fixture_toolchain_initialization_failed' }
  $environmentPath = Join-Path $initial.retainedRoot 'PRIVATE-initialized-environment.json'
  $environment = Get-Content -LiteralPath $environmentPath -Raw | ConvertFrom-Json -AsHashtable
  $cl = Join-Path $environment.VCToolsInstallDir 'bin/Hostx64/x64/cl.exe'
  $sourcePath = Join-Path $repo 'src/runtime/execution/windows-managed-launcher-native-bootstrap.c'
  $managedPath = Join-Path $repo 'src/runtime/execution/windows-managed-launcher-managed.exe'
  $expected = Get-Content -LiteralPath (Join-Path $repo 'src/runtime/execution/windows-managed-launcher-native.provenance.json') -Raw | ConvertFrom-Json
  [ordered]@{
    phase = 'selected_toolchain'
    vcToolsDirectoryVersion = $environment.VCToolsVersion
    windowsSdkVersion = $environment.WindowsSDKVersion
    compiler = Get-ClosedFileIdentity $cl
    linker = Get-ClosedFileIdentity (Join-Path $environment.VCToolsInstallDir 'bin/Hostx64/x64/link.exe')
    cFrontEnd = Get-ClosedFileIdentity (Join-Path $environment.VCToolsInstallDir 'bin/Hostx64/x64/c1.dll')
    staticCrt = Get-ClosedFileIdentity (Join-Path $environment.VCToolsInstallDir 'lib/x64/libcmt.lib')
    staticVcRuntime = Get-ClosedFileIdentity (Join-Path $environment.VCToolsInstallDir 'lib/x64/libvcruntime.lib')
    staticUcrt = Get-ClosedFileIdentity (Join-Path $environment.WindowsSdkDir ('Lib/' + $environment.WindowsSDKVersion + '/ucrt/x64/libucrt.lib'))
  } | ConvertTo-Json -Depth 4 -Compress | Write-Output
  $verifierTemp = Join-Path $owned 'verifier-temp'
  [IO.Directory]::CreateDirectory($verifierTemp) | Out-Null
  $originalTemp = [Environment]::GetEnvironmentVariable('TEMP', [EnvironmentVariableTarget]::Process)
  $originalTmp = [Environment]::GetEnvironmentVariable('TMP', [EnvironmentVariableTarget]::Process)
  try {
    [Environment]::SetEnvironmentVariable('TEMP', $verifierTemp, [EnvironmentVariableTarget]::Process)
    [Environment]::SetEnvironmentVariable('TMP', $verifierTemp, [EnvironmentVariableTarget]::Process)
    $bootstrapProof = (& (Join-Path $repo 'scripts/verify-windows-managed-launcher-bootstrap.ps1') -InitializedEnvironmentPath $environmentPath | Out-String | ConvertFrom-Json)
  } catch {
    $after = @(Get-ChildItem -LiteralPath $verifierTemp -Directory -Filter 'service-lasso-native-bootstrap-*')
    $compiledHash = 'unavailable'
    $comparison = $null
    if ($after.Count -eq 1 -and -not ($after[0].Attributes -band [IO.FileAttributes]::ReparsePoint)) {
      $compiled = Join-Path $after[0].FullName 'windows-managed-launcher-native.exe'
      $compiledItem = Get-Item -LiteralPath $compiled -Force -ErrorAction SilentlyContinue
      if ($null -ne $compiledItem -and -not $compiledItem.PSIsContainer -and -not ($compiledItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        [byte[]]$bytes = [IO.File]::ReadAllBytes($compiled)
        if ($bytes.Length -ge 512) {
          $pe = [BitConverter]::ToInt32($bytes, 0x3c)
          if ($pe -ge 0x40 -and $pe + 12 -le $bytes.Length -and $bytes[$pe] -eq 0x50 -and $bytes[$pe + 1] -eq 0x45) {
            [Array]::Clear($bytes, $pe + 8, 4)
            $sha = [Security.Cryptography.SHA256]::Create()
            try { $compiledHash = [Convert]::ToHexString($sha.ComputeHash($bytes)).ToLowerInvariant() } finally { $sha.Dispose() }
            [byte[]]$shipped = [IO.File]::ReadAllBytes((Join-Path $repo 'src/runtime/execution/windows-managed-launcher-native.exe'))
            $firstDifference = -1
            for ($index = 0; $index -lt [Math]::Min($bytes.Length, $shipped.Length); $index++) {
              if ($bytes[$index] -ne $shipped[$index]) { $firstDifference = $index; break }
            }
            if ($firstDifference -lt 0 -and $bytes.Length -ne $shipped.Length) { $firstDifference = [Math]::Min($bytes.Length, $shipped.Length) }
            $actualPe = Get-ClosedPeDescription $bytes
            $expectedPe = Get-ClosedPeDescription $shipped
            $differenceClass = if ($firstDifference -lt 0) { 'none' } elseif ($firstDifference -lt $expectedPe.peOffset) { 'header_before_pe' } else { 'header_or_unmapped' }
            foreach ($section in $expectedPe.sections) {
              if ($firstDifference -ge $section.rawOffset -and $firstDifference -lt [int64]$section.rawOffset + $section.rawSize) { $differenceClass = $section.section; break }
            }
            $comparison = [ordered]@{ firstDifferenceOffset = $firstDifference; firstDifferenceClass = $differenceClass; actual = $actualPe; expected = $expectedPe }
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
      compiler = Get-ClosedFileIdentity $cl
      linker = Get-ClosedFileIdentity (Join-Path $environment.VCToolsInstallDir 'bin/Hostx64/x64/link.exe')
      cFrontEnd = Get-ClosedFileIdentity (Join-Path $environment.VCToolsInstallDir 'bin/Hostx64/x64/c1.dll')
      staticCrt = Get-ClosedFileIdentity (Join-Path $environment.VCToolsInstallDir 'lib/x64/libcmt.lib')
      staticVcRuntime = Get-ClosedFileIdentity (Join-Path $environment.VCToolsInstallDir 'lib/x64/libvcruntime.lib')
      staticUcrt = Get-ClosedFileIdentity (Join-Path $environment.WindowsSdkDir ('Lib/' + $environment.WindowsSDKVersion + '/ucrt/x64/libucrt.lib'))
      sourceUsesFileMacro = ([IO.File]::ReadAllText($sourcePath).Contains('__FILE__'))
      comparison = $comparison
    } | ConvertTo-Json -Depth 6 -Compress | Write-Output
    throw 'fixture_shipped_bootstrap_reproduction_failed'
  } finally {
    [Environment]::SetEnvironmentVariable('TEMP', $originalTemp, [EnvironmentVariableTarget]::Process)
    [Environment]::SetEnvironmentVariable('TMP', $originalTmp, [EnvironmentVariableTarget]::Process)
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

param(
    [Parameter(Mandatory)][string]$InputPath,
    [Parameter(Mandatory)][string]$OutputPath
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw 'The synthetic MSI requires Windows x64 PowerShell.'
}
$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'The synthetic per-machine MSI lifecycle requires an elevated runner.'
}
if (-not [IO.Path]::IsPathFullyQualified($InputPath) -or
    -not [IO.Path]::IsPathFullyQualified($OutputPath) -or
    [IO.Path]::GetExtension($OutputPath) -ne '.msi') {
    throw 'Expected an absolute payload path and an absolute .msi output path.'
}
if (-not [IO.File]::Exists($InputPath)) { throw 'Missing synthetic payload.' }
if (Test-Path -LiteralPath $OutputPath) { throw 'The MSI output already exists.' }

$version = '5.0.2'
$expectedWixHash = 'F30EF0C74E2A986126539C5780BE93AC24E8136EAF723B1937B26272703AE173'
$product = '{E5705DD8-FACF-4B23-88B5-CC1A9066F41F}'
$installDir = Join-Path $env:ProgramFiles 'INT1501-Synthetic-Eight-MSI'
$registration = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$product"
$msiexec = Join-Path $env:SystemRoot 'System32\msiexec.exe'
$dotnet = (Get-Command dotnet.exe -CommandType Application).Source

function Get-Sha256([string]$Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
}

function Test-FixturePresent {
    (Test-Path -LiteralPath $installDir) -or (Test-Path -LiteralPath $registration)
}

function Invoke-MsiExec([string]$Action, [string]$Subject) {
    $arguments = @($Action, ('"{0}"' -f $Subject), '/qn', '/norestart')
    $process = Start-Process -FilePath $msiexec -ArgumentList $arguments -Wait -PassThru
    Write-Host "Windows Installer $Action exit=$($process.ExitCode)"
    $process.ExitCode
}

if (Test-FixturePresent) { throw 'The synthetic MSI identity already exists on this runner.' }

$stage = (New-Item -ItemType Directory -Path (
    Join-Path ([IO.Path]::GetTempPath()) ("int1501-msi-{0}" -f [guid]::NewGuid())
)).FullName
$needsUninstall = $false
try {
    $payloadHash = Get-Sha256 $InputPath
    $stagedPayload = Join-Path $stage 'fixture.txt'
    [IO.File]::Copy($InputPath, $stagedPayload)
    if ((Get-Sha256 $stagedPayload) -ne $payloadHash) { throw 'Staged payload hash mismatch.' }
    [IO.File]::Copy((Join-Path $PSScriptRoot 'fixture.wxs'), (Join-Path $stage 'fixture.wxs'))

    # The pinned .NET tool nupkg contains the complete WiX entry point and dependencies.
    $archive = Join-Path $stage 'wix.zip'
    Invoke-WebRequest -Uri "https://api.nuget.org/v3-flatcontainer/wix/$version/wix.$version.nupkg" `
        -OutFile $archive -TimeoutSec 120
    if ((Get-Sha256 $archive) -ne $expectedWixHash) { throw 'Pinned WiX archive hash mismatch.' }
    Write-Host "WiX archive SHA256=$expectedWixHash"
    Expand-Archive -LiteralPath $archive -DestinationPath (Join-Path $stage 'wix')
    $wix = Join-Path $stage 'wix\tools\net6.0\any\wix.dll'
    $actualWix = & $dotnet $wix --version
    if ($LASTEXITCODE -ne 0 -or $actualWix -notmatch '^5\.0\.2(?:\+|$)') {
        throw 'WiX 5.0.2 failed to start or reported the wrong version.'
    }
    Write-Host "WiX $actualWix"

    $fixture = Join-Path $stage 'fixture.msi'
    Push-Location -LiteralPath $stage
    try {
        & $dotnet $wix build fixture.wxs -arch x64 -o $fixture
        if ($LASTEXITCODE -ne 0) { throw "WiX build failed with exit $LASTEXITCODE." }
    } finally {
        Pop-Location
    }
    $fixtureHash = Get-Sha256 $fixture
    Write-Host "Windows Installer $((Get-Item -LiteralPath $msiexec).VersionInfo.FileVersion)"

    $needsUninstall = $true
    if ((Invoke-MsiExec '/i' $fixture) -ne 0) { throw 'Quiet MSI installation failed.' }
    $displayName = Get-ItemPropertyValue -LiteralPath $registration -Name DisplayName
    if ($displayName -ne 'INT-1501 Synthetic Eight MSI') { throw 'Unexpected MSI registration.' }
    $installedHash = Get-Sha256 (Join-Path $installDir 'fixture.txt')
    if ($installedHash -ne $payloadHash) { throw 'Installed payload hash mismatch.' }

    if ((Invoke-MsiExec '/x' $product) -ne 0) { throw 'Quiet MSI removal failed.' }
    if (Test-FixturePresent) { throw 'MSI removal left the fixture directory or registration.' }
    $needsUninstall = $false

    if ((Get-Sha256 $fixture) -ne $fixtureHash) { throw 'MSI bytes changed during the lifecycle.' }
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($OutputPath))
    [IO.File]::Copy($fixture, $OutputPath)
    if ((Get-Sha256 $OutputPath) -ne $fixtureHash) {
        [IO.File]::Delete($OutputPath)
        throw 'Final MSI hash mismatch.'
    }
} finally {
    try {
        if ($needsUninstall) {
            $cleanupExit = Invoke-MsiExec '/x' $product
            if ($cleanupExit -notin @(0, 1605) -or (Test-FixturePresent)) {
                throw 'Windows Installer could not clean up the synthetic fixture.'
            }
        }
    } finally {
        # Use literal filesystem paths; remove only this invocation's staging directory.
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}

Write-Host "Synthetic MSI ProductCode=$product installed payload SHA256=$installedHash; MSI SHA256=$fixtureHash"

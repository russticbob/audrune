param(
    [Parameter(Mandatory=$true)][string]$Msi,
    [string]$UpgradeMsi
)
$ErrorActionPreference = 'Stop'
$Msi = (Resolve-Path $Msi).Path
if ($UpgradeMsi) { $UpgradeMsi = (Resolve-Path $UpgradeMsi).Path }
$root = Join-Path $env:LOCALAPPDATA 'Programs\Audrune'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Audrune.lnk'
$exe = Join-Path $root 'audrune.exe'
$logRoot = Join-Path $env:RUNNER_TEMP 'audrune-msi-tests'
New-Item -Path $logRoot -ItemType Directory -Force | Out-Null
function UserPathEntries {
    @(([Environment]::GetEnvironmentVariable('Path','User') -split ';') |
      Where-Object { $_ } | ForEach-Object { $_.TrimEnd('\') })
}
function Invoke-Msi([string]$verb,[string]$file,[string]$log) {
    $args = "$verb `"$file`" /qn /norestart /l*v `"$(Join-Path $logRoot $log)`""
    $p = Start-Process -FilePath msiexec.exe -ArgumentList $args -Wait -PassThru
    if ($p.ExitCode -notin @(0,3010)) {
        Get-Content (Join-Path $logRoot $log) -Tail 70
        throw "MSI $verb failed with exit code $($p.ExitCode)"
    }
}
function Assert-Installed {
    $required = @('audrune.exe','LICENSE','README.md','assets\demo\audrune-demo.flac',
                  'assets\freedoom\prboom_libretro.dll','assets\mayor\mayor_core.dll',
                  'assets\goingup\tower.exe','assets\choochoo\openttd.exe',
                  'assets\choochoo\baseset\opengfx-7.1\opengfx.obg')
    foreach ($f in $required) {
        if (!(Test-Path -LiteralPath (Join-Path $root $f) -PathType Leaf)) {
            throw "Missing installed file: $f"
        }
    }
    if (@(UserPathEntries | Where-Object { $_ -ieq $root }).Count -ne 1) {
        throw "PATH should contain exactly one Audrune entry: $(UserPathEntries)"
    }
    foreach ($entry in $originalUserPath) {
        if ($entry -notin (UserPathEntries)) { throw "User PATH entry lost: $entry" }
    }
    if (!(Test-Path $menu)) { throw "Start menu shortcut missing" }
    $lnk = (New-Object -ComObject WScript.Shell).CreateShortcut($menu)
    if ($lnk.TargetPath -notlike '*\WindowsPowerShell\v1.0\powershell.exe' -or
        $lnk.WorkingDirectory.TrimEnd('\') -ine $root -or
        $lnk.Arguments -notmatch 'audrune\.exe') {
        throw "Wrong shortcut target or working directory: $($lnk.TargetPath) $($lnk.Arguments) $($lnk.WorkingDirectory)"
    }
    # Child processes normally inherit the parent environment, which was
    # started before installation. Reconstruct a fresh terminal's PATH.
    $savedPath = $env:Path
    try {
        $env:Path = @([Environment]::GetEnvironmentVariable('Path','Machine'),
                       [Environment]::GetEnvironmentVariable('Path','User')) -join ';'
        if ((Get-Command audrune.exe -CommandType Application -ErrorAction Stop).Source -ine $exe) {
            throw "audrune did not resolve to the installed binary"
        }
        if ((& audrune.exe --version) -notmatch '^audrune ' -or $LASTEXITCODE -ne 0) {
            throw "Installed player failed its version check"
        }
    } finally { $env:Path = $savedPath }
}
$originalUserPath = @(UserPathEntries)
if ((Test-Path $root) -or (Test-Path $menu) -or ($root -in $originalUserPath)) {
    throw 'This smoke test requires a clean test account'
}
$installed = $Msi
$env:XDG_DATA_HOME = Join-Path $logRoot 'user-data'
New-Item -ItemType Directory -Path $env:XDG_DATA_HOME -Force | Out-Null
$sentinel = Join-Path $env:XDG_DATA_HOME 'preserve-user-data.txt'
'keep' | Set-Content $sentinel
try {
    Invoke-Msi '/i' $Msi 'install.log'
    Assert-Installed
    Invoke-Msi '/fa' $Msi 'repair.log'
    Assert-Installed
    if ($UpgradeMsi) {
        Invoke-Msi '/i' $UpgradeMsi 'upgrade.log'
        $installed = $UpgradeMsi
        Assert-Installed
    }
    Invoke-Msi '/x' $installed 'uninstall.log'
    $installed = $null
    if ((Test-Path $exe) -or (Test-Path $menu) -or ($root -in (UserPathEntries))) {
        throw 'Uninstall left application files, shortcut, or PATH behind'
    }
    foreach ($entry in $originalUserPath) {
        if ($entry -notin (UserPathEntries)) { throw "Uninstall lost original PATH entry: $entry" }
    }
    if (!(Test-Path $sentinel)) { throw 'Uninstall removed user data' }
    Write-Host 'MSI installation, PATH, shortcut, repair, upgrade, and uninstall checks passed.'
} finally {
    if ($installed -and (Test-Path $exe)) {
        try { Invoke-Msi '/x' $installed 'cleanup.log' } catch { Write-Warning $_ }
    }
}

# Windows end-to-end acceptance for P9 (run by .github/workflows/service-e2e.yml
# on a GitHub-hosted Windows runner with an elevated administrator account):
#   install SCM service -> service Running/AUTO_START -> app client status/start
#   real mihomo core through the service -> core /version on the owner pipe ->
#   status/logs/stop -> uninstall -> assert service, ProgramData state and
#   processes are gone and upstream service paths did not change.
$ErrorActionPreference = 'Stop'

$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root

$Version = 'v1.19.35'
$Name = 'clash_verge_nsh_service'
$State = Join-Path $env:ProgramData 'clash-verge-nsh-service'
$ServiceBin = Join-Path $Root 'ext\clash-verge-native\target\debug\clash-verge-nsh-service.exe'
$Work = Join-Path $Root '.tmp\service-e2e-windows'

function Section($text) { Write-Host "`n== $text ==" }
function Fail($text) { Write-Host "FAIL: $text" -ForegroundColor Red; exit 1 }

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Fail 'the runner is not elevated; the Windows service E2E needs an administrator token'
}
if (-not (Test-Path $ServiceBin)) { Fail "missing service binary $ServiceBin" }

$UpstreamNames = @('clash-verge-service')
$UpstreamBefore = @()
foreach ($n in $UpstreamNames) {
    $svc = Get-Service -Name $n -ErrorAction SilentlyContinue
    $UpstreamBefore += if ($svc) { "$n=$($svc.Status)" } else { "$n=absent" }
}

function Cleanup {
    try {
        & sc.exe stop $Name | Out-Null
        & sc.exe delete $Name | Out-Null
        Start-Sleep -Seconds 1
        if (Test-Path $State) { Remove-Item -Recurse -Force $State -ErrorAction SilentlyContinue }
    } catch {}
}

try {
    Section 'upstream service paths before'
    $UpstreamBefore | ForEach-Object { Write-Host $_ }

    Section 'fetch the bundled mihomo release for Windows'
    if (Test-Path $Work) { Remove-Item -Recurse -Force $Work }
    New-Item -ItemType Directory -Path (Join-Path $Work 'home\core') | Out-Null
    $asset = "mihomo-windows-amd64-v2-$Version.zip"
    $zip = Join-Path $Work 'mihomo.zip'
    Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/MetaCubeX/mihomo/releases/download/$Version/$asset" -OutFile $zip
    Expand-Archive -Path $zip -DestinationPath (Join-Path $Work 'unpack') -Force
    $unpacked = Get-ChildItem (Join-Path $Work 'unpack') -Filter '*.exe' | Select-Object -First 1
    if (-not $unpacked) { Fail 'no executable inside the mihomo zip' }
    $core = Join-Path $Work 'home\core\verge-mihomo.exe'
    Copy-Item $unpacked.FullName $core
    & $core -v | Select-Object -First 1 | ForEach-Object { Write-Host $_ }
    $coreHash = (Get-FileHash -Path $core -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host "core sha256: $coreHash"

    @"
mode: rule
log-level: info
mixed-port: 17890
allow-lan: false
ipv6: false
unified-delay: true
rules:
  - MATCH,DIRECT
"@ | Set-Content -Path (Join-Path $Work 'home\clash-verge.yaml') -Encoding Ascii

    Section 'install Windows service'
    & $ServiceBin install --core $core --sha256 $coreHash
    if ($LASTEXITCODE -ne 0) { Fail "service install exited $LASTEXITCODE" }
    $svc = Get-Service -Name $Name -ErrorAction SilentlyContinue
    if (-not $svc) { Fail "service $Name is not registered" }
    if ($svc.Status -ne 'Running') { Fail "service status is $($svc.Status), expected Running" }
    $qc = (& sc.exe qc $Name) -join "`n"
    Write-Host $qc
    if ($qc -notmatch 'AUTO_START') { Fail 'service start type is not AUTO_START' }
    $installedBin = Join-Path $State 'bin\clash-verge-nsh-service.exe'
    $installedCore = Join-Path $State 'cores\verge-mihomo.exe'
    if (-not (Test-Path $installedBin)) { Fail "missing $installedBin" }
    if (-not (Test-Path $installedCore)) { Fail "missing $installedCore" }
    if (-not (Test-Path (Join-Path $State 'install.json'))) { Fail 'install manifest missing' }
    Write-Host "service: $($svc.Name) status=$($svc.Status) startType=Auto"

    Section 'app client starts and stops the core through the service'
    $env:NSH_SERVICE_E2E_HOME = Join-Path $Work 'home'
    # The elevated runner creates directories owned by Administrators; the
    # service authenticates the app root by the current user's SID.
    & icacls $env:NSH_SERVICE_E2E_HOME /setowner "$env:USERDOMAIN\$env:USERNAME" /T /C | Out-Null
    & cargo test --manifest-path ext/clash-verge-native/Cargo.toml --features server --lib `
        app_service_round_trip_cross_platform -- --ignored --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { Fail "app service round-trip test exited $LASTEXITCODE" }

    Section 'uninstall Windows service'
    & $ServiceBin uninstall
    if ($LASTEXITCODE -ne 0) { Fail "service uninstall exited $LASTEXITCODE" }

    Section 'verify no residue'
    if (Get-Service -Name $Name -ErrorAction SilentlyContinue) { Fail "service $Name still exists" }
    if (Test-Path $State) { Fail "state directory $State still exists" }
    if (Get-Process -Name 'clash-verge-nsh-service' -ErrorAction SilentlyContinue) {
        Fail 'service process is still running'
    }
    if (Get-Process -Name 'verge-mihomo' -ErrorAction SilentlyContinue) {
        Fail 'core process is still running'
    }
    Write-Host 'service registration, ProgramData state and processes removed'

    Section 'upstream service paths after'
    $UpstreamAfter = @()
    foreach ($n in $UpstreamNames) {
        $other = Get-Service -Name $n -ErrorAction SilentlyContinue
        $UpstreamAfter += if ($other) { "$n=$($other.Status)" } else { "$n=absent" }
    }
    $UpstreamAfter | ForEach-Object { Write-Host $_ }
    if (($UpstreamBefore -join '|') -ne ($UpstreamAfter -join '|')) { Fail 'upstream service state changed' }

    Write-Host 'PASS: Windows service E2E succeeded'
} finally {
    if (Get-Service -Name $Name -ErrorAction SilentlyContinue) { Cleanup }
}

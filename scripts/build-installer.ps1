param(
    [string]$Repository,
    [string]$ManifestUrl,
    [string]$Tag
)

$ErrorActionPreference = "Stop"
$toml = Get-Content (Join-Path $PSScriptRoot "..\Cargo.toml") -Raw
if ($toml -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw "Não encontrei a versão no Cargo.toml." }
$version = $Matches[1]
if ($Repository) {
    $repo = $Repository.TrimEnd('/')
    if (-not $ManifestUrl) { $ManifestUrl = "https://github.com/$repo/releases/latest/download/latest.json" }
    $env:LAUNCHER_RP_UPDATE_MANIFEST_URL = $ManifestUrl
} else {
    $repo = $null
    Remove-Item Env:LAUNCHER_RP_UPDATE_MANIFEST_URL -ErrorAction SilentlyContinue
}

$cargo = Get-Command cargo.exe -ErrorAction SilentlyContinue
$cargoPath = if ($cargo) { $cargo.Source } else { Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe" }
if (-not (Test-Path $cargoPath)) { throw "Cargo não encontrado. Instale Rust e abra um novo terminal." }
& $cargoPath build --release
if ($LASTEXITCODE -ne 0) { throw "A compilação Rust falhou." }

$iscc = Get-Command ISCC.exe -ErrorAction SilentlyContinue
$isccPath = if ($iscc) { $iscc.Source } else { $null }
if (-not $isccPath) {
    $candidates = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "$env:USERPROFILE\AppData\Local\Programs\Inno Setup 6\ISCC.exe"
    )
    $isccPath = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $isccPath) { throw "Instale o Inno Setup 6 para gerar o instalador." }

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$out = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $out | Out-Null
$iss = Join-Path $root "installer\LauncherRP.iss"
& $isccPath "/DAppVersion=$version" "/O$out" $iss
if ($LASTEXITCODE -ne 0) { throw "A criação do instalador falhou." }

$installer = Join-Path $out "LauncherRP-Setup.exe"
$launcher = Join-Path $out "LauncherRP.exe"
Copy-Item -LiteralPath (Join-Path $root "target\release\launcher-rp.exe") -Destination $launcher -Force
$hash = (Get-FileHash -Algorithm SHA256 $installer).Hash.ToLowerInvariant()
$launcherHash = (Get-FileHash -Algorithm SHA256 $launcher).Hash.ToLowerInvariant()
if ($repo) {
    $tag = if ($Tag) { $Tag } else { "v$version" }
    if ($tag -ne "v$version") { throw "A tag ($tag) precisa corresponder à versão do Cargo.toml (v$version)." }
    $manifest = [ordered]@{
        version = $version
        installer_url = "https://github.com/$repo/releases/download/$tag/LauncherRP-Setup.exe"
        launcher_url = "https://github.com/$repo/releases/download/$tag/LauncherRP.exe"
        sha256 = $hash
        launcher_sha256 = $launcherHash
        notes = "Atualização Launcher RP $version"
    }
    $json = $manifest | ConvertTo-Json
    [System.IO.File]::WriteAllText((Join-Path $out "latest.json"), $json, [System.Text.UTF8Encoding]::new($false))
}
Write-Host "Build pronto: $installer"
if ($repo) { Write-Host "Manifesto pronto: $(Join-Path $out 'latest.json')" }
else { Write-Host "Atualizações ainda não configuradas: informe o repositório com -Repository owner/nome." }

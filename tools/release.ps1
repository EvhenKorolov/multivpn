# Собирает установщик, подписывает его и выкладывает релиз на GitHub.
# Перед запуском: поднять version в Cargo.toml, закоммитить и отправить.
#   pwsh tools/release.ps1 -Notes "Что нового"           выложить
#   pwsh tools/release.ps1 -Notes "Что нового" -DryRun   только собрать
param([Parameter(Mandatory)][string]$Notes, [switch]$DryRun, [string]$Key = "$HOME\.tauri\multivpn.key")
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$repo = 'EvhenKorolov/multivpn'
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
if (-not (Test-Path $Key)) { throw "Нет ключа подписи: $Key. Без него установленные программы не примут обновление." }
if (-not $DryRun -and (git status --porcelain)) { throw 'Есть незакоммиченные изменения.' }

# Не оставляем в программе пути этого компьютера.
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$HOME\.cargo=cargo", "--remap-path-prefix=$HOME\.rustup=rustup", "--remap-path-prefix=$PWD=multivpn") -join [char]0x1f
$env:TAURI_SIGNING_PRIVATE_KEY = $Key
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ''
npx --yes '@tauri-apps/cli@2' build
if ($LASTEXITCODE) { throw 'Сборка не удалась' }

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$bundle = "$target\release\bundle\nsis"
$name = "MultiVPN_${version}_x64-setup.exe"
[ordered]@{
    version   = $version
    notes     = $Notes
    pub_date  = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    platforms = @{ 'windows-x86_64' = @{
        signature = (Get-Content "$bundle\$name.sig" -Raw).Trim()
        url       = "https://github.com/$repo/releases/download/v$version/$name"
    } }
} | ConvertTo-Json -Depth 5 | Set-Content "$bundle\latest.json"
if ($DryRun) { "Готово: $bundle\$name"; return }
gh release create "v$version" "$bundle\$name" "$bundle\latest.json" --repo $repo --title "MultiVPN $version" --notes $Notes
if ($LASTEXITCODE) { throw 'Релиз не создан' }

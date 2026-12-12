# 原样转发CLI参数（包括 --），避免PowerShell高级参数绑定截获选项。
[string[]]$TauriArgs = $args
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'env.ps1')
if ($TauriArgs[0] -eq 'build' -and !($TauriArgs -match '^(--help|-h|--no-default-features)$')) {
    $target = $env:CARGO_TARGET_DIR
    if (!$target) { $target = Join-Path $projectRoot 'src-tauri/target' }
    $triple = [regex]::Match(($TauriArgs -join ' '), '(?:^|\s)(?:--target|-t)[= ]([\w-]+)(?:\s|$)')
    if ($triple.Success) { $target = Join-Path $target $triple.Groups[1].Value }
    $profile = if ($TauriArgs -contains '--debug' -or $TauriArgs -contains '-d') { 'debug' } else { 'release' }
    & (Join-Path $PSScriptRoot 'prepare-paddle-ocr.ps1') -BinaryDirectory (Join-Path $target $profile)
}
$cli=Join-Path (Split-Path $PSScriptRoot -Parent) 'node_modules\@tauri-apps\cli\tauri.js'
& node $cli @TauriArgs
exit $LASTEXITCODE

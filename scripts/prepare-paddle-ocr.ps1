param(
    [uri]$Endpoint = 'https://huggingface.co',
    [string]$BinaryDirectory
)

$ErrorActionPreference = 'Stop'
if (!(Get-Command Get-FileHash -ErrorAction SilentlyContinue)) {
    Import-Module (Join-Path $PSHOME 'Modules/Microsoft.PowerShell.Utility/Microsoft.PowerShell.Utility.psd1')
}
$root = Split-Path $PSScriptRoot -Parent
$manifest = Get-Content -LiteralPath (Join-Path $root 'src-tauri/ocr-models.json') -Raw | ConvertFrom-Json
$output = Join-Path $root '.tools/ocr'

function Receive-OcrAsset([string]$Url, [string]$Path, [string]$Hash) {
    if (Test-Path -LiteralPath $Path) {
        if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne $Hash) {
            throw "SHA-256 mismatch: $Path"
        }
        return
    }
    $partial = "$Path.$([guid]::NewGuid()).part"
    try {
        Invoke-WebRequest -Uri $Url -UseBasicParsing -OutFile $partial
        if ((Get-FileHash -LiteralPath $partial -Algorithm SHA256).Hash -ne $Hash) {
            throw "SHA-256 mismatch: $Url"
        }
        [IO.File]::Move($partial, $Path)
    } finally {
        if (Test-Path -LiteralPath $partial) { Remove-Item -LiteralPath $partial }
    }
}

foreach ($model in @('small_det', 'small_rec')) {
    $directory = Join-Path $output $model
    New-Item -ItemType Directory -Force -Path $directory | Out-Null
    $revision = $manifest.$model.revision
    $base = "$($Endpoint.AbsoluteUri.TrimEnd('/'))/PaddlePaddle/PP-OCRv6_${model}_onnx/resolve/$revision"
    foreach ($ext in @('onnx', 'yml')) {
        $source = Join-Path $directory "inference.$ext"
        $hash = $manifest.$model.$ext
        Receive-OcrAsset "$base/inference.$ext" $source $hash
        if (!$BinaryDirectory) { continue }
        $destination = Join-Path $BinaryDirectory "ocr/$model"
        New-Item -ItemType Directory -Force -Path $destination | Out-Null
        $asset = Join-Path $destination "inference.$ext"
        if ((Test-Path -LiteralPath $asset) -and (Get-FileHash -LiteralPath $asset).Hash -eq $hash) { continue }
        Copy-Item -LiteralPath $source -Destination $asset
        if ((Get-FileHash -LiteralPath $asset).Hash -ne $hash) { throw "SHA-256 mismatch: $asset" }
    }
    Write-Output "Verified $directory"
}

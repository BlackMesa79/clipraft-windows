param(
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory)][string]$Materials
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'env.ps1')
Add-Type -AssemblyName System.IO.Compression.FileSystem
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$licenses = (Resolve-Path -LiteralPath $Materials).Path
$version = (Get-Content (Join-Path $projectRoot 'package.json') -Raw | ConvertFrom-Json).version
$target = $env:CARGO_TARGET_DIR
if (!$target) { $target = Join-Path $projectRoot 'src-tauri/target' }
$binary = Join-Path $target 'release/ClipRaft.exe'
$utf8 = [Text.UTF8Encoding]::new($false)

function New-VariantArchive([string]$Directory, [string]$Name) {
    $files = Get-ChildItem -LiteralPath $Directory -Recurse -File | Sort-Object FullName
    $checksums = foreach ($file in $files) {
        $relative = $file.FullName.Substring($Directory.Length + 1).Replace('\', '/')
        "$( (Get-FileHash -LiteralPath $file.FullName).Hash )  $relative"
    }
    [IO.File]::WriteAllLines((Join-Path $Directory 'SHA256SUMS.txt'), [string[]]$checksums, $utf8)
    $archive = Join-Path $output "ClipRaft-$version-windows-x64-$Name.zip"
    [IO.Compression.ZipFile]::CreateFromDirectory($Directory, $archive)
    Get-FileHash -LiteralPath $archive
}

function Build-OcrVariant([string]$Variant, [string]$Name, [string[]]$Flags) {
    $materialsPath = Join-Path $licenses $Variant
    $inventory = Get-Content (Join-Path $materialsPath '依赖清单.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $deps = & cargo tree --manifest-path src-tauri/Cargo.toml --locked --features custom-protocol @Flags --prefix none --edges normal,build
    if ($LASTEXITCODE) { throw "依赖检查失败 $Name" }
    $expected = $deps | ForEach-Object { ($_ -split ' ')[0..1] -join ' ' } | Sort-Object -Unique
    $listed = $inventory | Where-Object ecosystem -eq 'cargo' | ForEach-Object { "$($_.name) v$($_.version)" }
    if (Compare-Object ($expected | Where-Object { $_ -ne "clipraft-windows v$version" }) $listed) {
        throw "第三方清单与构建依赖不一致 $Name"
    }
    & cargo build --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol @Flags
    if ($LASTEXITCODE) { throw "编译失败 $Name" }
    if ((Get-Item $binary).VersionInfo.ProductVersion -ne $version) { throw '程序版本不匹配' }
    # 每次从空目录按清单组包，避免共用 target 中的旧模型进入系统版。
    $directory = (New-Item -ItemType Directory -Path (Join-Path $output $Variant)).FullName
    Copy-Item -LiteralPath $binary -Destination (Join-Path $directory 'ClipRaft.exe')
    Copy-Item -LiteralPath 'LICENSE','THIRD-PARTY-NOTICES.md' -Destination $directory
    Copy-Item -LiteralPath $materialsPath -Destination (Join-Path $directory 'THIRD-PARTY') -Recurse
    $usage = '本版使用 Windows OCR，需要安装对应语言的光学字符识别功能。'
    if ($Variant -eq 'paddle') {
        & (Join-Path $PSScriptRoot 'prepare-paddle-ocr.ps1') -BinaryDirectory $directory
        Copy-Item -LiteralPath 'src-tauri/ocr-models.json' -Destination (Join-Path $directory 'ocr')
        $usage = '请保留与程序同级的 ocr 目录。本版使用本地 PaddleOCR，无需 Windows OCR 语言包。'
    }
    $intro = "片筏剪贴板 $version · $Name`n`n退出旧实例，解压到独立文件夹，运行 ClipRaft.exe，按 Alt+V 打开主面板。`n`n$usage`n"
    [IO.File]::WriteAllText((Join-Path $directory '使用说明.md'), $intro, $utf8)
    New-VariantArchive $directory $Name
}

Push-Location $projectRoot
try {
    New-Item -ItemType Directory -Path $output | Out-Null
    & npm run build
    if ($LASTEXITCODE) { throw '前端构建失败' }
    Build-OcrVariant 'windows' 'WindowsOCR' @('--no-default-features')
    Build-OcrVariant 'paddle' 'PaddleOCR' @()
} finally {
    Pop-Location
}

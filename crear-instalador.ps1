# Compila el launcher y lo mete, con nuestros scripts de la carpeta Larp, en un único instalador:
# dist\LarpLauncher-Setup.exe. Los scripts se toman de la carpeta Larp de pruebas (la que se usa a diario).
# Con -Publicar, además crea la versión v<version de Cargo.toml> en github.com/SamHDQ/larp-launcher
# con LarpLauncher.exe (lo que descarga la actualización automática), el instalador y sus huellas.
param([string]$Larp = 'C:\Users\samue\Proyectos\larp-prueba', [switch]$Publicar, [string]$Notas = '')
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$payload = Join-Path $here 'instalador\payload'
New-Item -ItemType Directory -Force $payload, (Join-Path $here 'dist') | Out-Null

Write-Host 'Compilando el launcher...'
cargo build --release -p larp-launcher --manifest-path (Join-Path $here 'Cargo.toml')
if ($LASTEXITCODE) { throw 'no compila el launcher' }

Copy-Item (Join-Path $here 'target\release\larp-launcher.exe') (Join-Path $payload 'LarpLauncher.exe') -Force
foreach ($f in 'bin\launch.ps1', 'bin\actualizar.ps1', 'actualizar.cmd', 'preparar.cmd', 'options.ini') {
    Copy-Item (Join-Path $Larp $f) (Join-Path $payload (Split-Path -Leaf $f)) -Force
}

Write-Host 'Compilando el instalador...'
# Que vuelva a leer el payload aunque solo hayan cambiado esos archivos.
(Get-Item (Join-Path $here 'instalador\src\instalar.rs')).LastWriteTime = Get-Date
cargo build --release -p larp-instalador --manifest-path (Join-Path $here 'Cargo.toml')
if ($LASTEXITCODE) { throw 'no compila el instalador' }

$dist = Join-Path $here 'dist'
$out = Join-Path $dist 'LarpLauncher-Setup.exe'
Copy-Item (Join-Path $here 'target\release\LarpLauncher-Setup.exe') $out -Force
Copy-Item (Join-Path $payload 'LarpLauncher.exe') (Join-Path $dist 'LarpLauncher.exe') -Force
$sums = foreach ($f in 'LarpLauncher.exe', 'LarpLauncher-Setup.exe') { "$((Get-FileHash (Join-Path $dist $f) -Algorithm SHA256).Hash)  $f" }
$sums | Set-Content -Encoding ascii (Join-Path $dist 'SHA256SUMS.txt')
Write-Host ("Listo: {0} ({1:N1} MB)" -f $out, ((Get-Item $out).Length / 1MB))

if ($Publicar) {
    $version = (Select-String -Path (Join-Path $here 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    $tag = "v$version"
    if (-not $Notas) { $Notas = "Larp Launcher $tag. Install with LarpLauncher-Setup.exe; existing launchers update themselves." }
    Write-Host "Publicando $tag en github.com/SamHDQ/larp-launcher..."
    gh release create $tag (Join-Path $dist 'LarpLauncher.exe') $out (Join-Path $dist 'SHA256SUMS.txt') -R SamHDQ/larp-launcher --title "Larp Launcher $tag" --notes $Notas
    if ($LASTEXITCODE) { throw 'no se pudo publicar' }
}

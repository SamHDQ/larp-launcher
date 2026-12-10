# Compila el launcher y lo mete, con nuestros scripts de la carpeta Larp, en un único instalador:
# dist\LarpLauncher-Setup.exe. Los scripts se toman de la carpeta Larp de pruebas (la que se usa a diario).
param([string]$Larp = 'C:\Users\samue\Proyectos\larp-prueba')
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

$out = Join-Path $here 'dist\LarpLauncher-Setup.exe'
Copy-Item (Join-Path $here 'target\release\LarpLauncher-Setup.exe') $out -Force
$hash = (Get-FileHash $out -Algorithm SHA256).Hash
"$hash  LarpLauncher-Setup.exe" | Set-Content -Encoding ascii (Join-Path $here 'dist\SHA256SUMS.txt')
Write-Host ("Listo: {0} ({1:N1} MB)" -f $out, ((Get-Item $out).Length / 1MB))

# Installa il plugin compilato in Open CAD Studio (Windows).
# Uso: .\scripts\install-plugin.ps1   (dopo: cd plugin; cargo build --release)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dll = Join-Path $root 'plugin\target\release\opencad_plan2dxf_plugin.dll'
if (-not (Test-Path $dll)) { throw "Plugin non compilato: manca $dll" }
if (Get-Process -Name 'opencad*' -ErrorAction SilentlyContinue) {
    throw 'Chiudi Open CAD Studio prima di installare il plugin.'
}
$dest = Join-Path $env:APPDATA 'OpenCADStudio\plugins\opencad.plan2dxf'
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item $dll (Join-Path $dest 'opencad.plan2dxf-windows-x86_64.dll') -Force
Copy-Item (Join-Path $root 'plugin\plugin.toml') $dest -Force
# The model that reads the words of scans (CC BY-SA 4.0, see models\LICENSE.md).
Copy-Item (Join-Path $root 'models\text-recognition.onnx') $dest -Force
Copy-Item (Join-Path $root 'models\LICENSE.md') (Join-Path $dest 'LICENSE-models.md') -Force
Set-Content -Path (Join-Path $dest '.source_repo') -Value 'Macchecaspita/opencad-plan2dxf' -NoNewline
Get-ChildItem -Force $dest | Format-Table Name, Length, LastWriteTime
Write-Host "Plan2DXF installato in $dest"

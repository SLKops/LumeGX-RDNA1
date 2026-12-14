# Run in a Visual Studio x64 developer shell, from this checkout.
[CmdletBinding()]
param(
    [string]$Source='E:\LumeGX-RDNA1',
    [ValidatePattern('^[A-Za-z0-9-]+$')][string]$Name='rat-speed',
    [switch]$Test
)
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$dest=Join-Path $project "target\$Name"
if (Test-Path -LiteralPath $dest) {throw "Choose a fresh build name. $dest already exists."}
python "$PSScriptRoot\prepare.py" --source "$Source" --name "$Name"
if ($LASTEXITCODE) {throw 'Could not prepare the pinned renderer.'}
Push-Location -LiteralPath $dest
try {
    if ($Test) {
        cargo test --locked -p larp-gpu -p larp-shader --lib --target-dir "$dest\target" -j 3 -- --test-threads=2
        if ($LASTEXITCODE) {throw 'Library tests failed.'}
    }
    cargo build --locked --release --target-dir "$dest\target" -j 5 -p larp
    if ($LASTEXITCODE) {throw 'Renderer build failed.'}
    & "$PSScriptRoot\package.ps1" -Build $dest
} finally {
    Pop-Location
}

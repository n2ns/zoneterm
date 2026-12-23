# Build the per-user x64 installer from any working directory.
$ErrorActionPreference = 'Stop'
$compiler = @(
    (Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue).Source
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
if (!$compiler) { throw 'Inno Setup 6 is required. Install it or put ISCC.exe on PATH.' }

Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
$encoding = [Console]::OutputEncoding
$flags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    # Cargo prints UTF-8, and Windows PowerShell decodes it with the console code page.
    [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
    $json = & cargo.exe metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed.' }
    $metadata = $json | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -eq 'n2n-terminal').version
    if (!$version) { throw 'Cargo did not report the n2n-terminal version.' }
    $output = Join-Path $metadata.target_directory 'installer'

    # The program names source files in panic messages. Leave the user name and local folders out.
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        "--remap-path-prefix=$env:USERPROFILE=~"
        "--remap-path-prefix=$($metadata.workspace_root)=n2n-terminal"
    ) -join [char]0x1f
    $exe = & cargo.exe build --release --locked --bin n2n-terminal --message-format=json-render-diagnostics |
        ForEach-Object {
            $artifact = $_ | ConvertFrom-Json
            if ($artifact.reason -eq 'compiler-artifact' -and $artifact.target.name -eq 'n2n-terminal') {
                $artifact.executable
            }
        }
    if ($LASTEXITCODE -ne 0 -or !$exe) { throw 'Release build failed.' }
    $bin = Split-Path -Parent $exe
    $reader = [System.IO.BinaryReader]::new([System.IO.File]::OpenRead($exe))
    try {
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw 'The installer requires an x64 Windows executable.'
        }
    } finally {
        $reader.Dispose()
    }

    [void][System.IO.Directory]::CreateDirectory($output)
    & $compiler "/DAppVersion=$version" "/DBinDir=$bin" "/O$output" "$PSScriptRoot\setup.iss"
    if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed.' }
    $installer = Get-Item -LiteralPath (Join-Path $output "N2N-Terminal-$version-x64-Setup.exe")
    if (!$installer.Length) { throw 'The installer is empty.' }
    $installer.FullName
} finally {
    [Console]::OutputEncoding = $encoding
    $env:CARGO_ENCODED_RUSTFLAGS = $flags
    Pop-Location
}

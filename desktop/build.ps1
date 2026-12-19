# Builds dist\Ovoz and installs it for the current user. With -NoInstall: only builds it.
param([switch]$NoInstall)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:PATH += ";$env:USERPROFILE\.cargo\bin"

function Invoke-Tool($name) {
    # Native tools write progress to stderr, which must not count as a failure.
    $ErrorActionPreference = 'Continue'
    & $name @args
    if ($LASTEXITCODE -ne 0) { throw "$name failed with code $LASTEXITCODE" }
}

foreach ($tool in 'git', 'cargo') {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "$tool is not installed: see README.md" }
}

# The speech recognition library and its models.
$commit = '70dc7786290e6481693242ab9f296b6e446576e1'
$models = 'uz.tzf', 'en-ru-uk.tzf', 'silero_vad.onnx'
$tinyasr = 'vendor\tinyasr'
if (-not (Test-Path "$tinyasr\models\silero_vad.onnx.gz")) {
    Invoke-Tool git init -q $tinyasr
    if (-not (git -C $tinyasr remote)) { Invoke-Tool git -C $tinyasr remote add origin https://github.com/dkaraush/tinyasr.git }
    $files = @('/*', '!/models/*', '!/web/') + ($models | ForEach-Object { "/models/$_.gz" })
    Invoke-Tool git -C $tinyasr sparse-checkout set --no-cone @files
    Invoke-Tool git -C $tinyasr fetch -q --depth 1 --filter=blob:none origin $commit
    Invoke-Tool git -C $tinyasr checkout -q FETCH_HEAD
}
New-Item -ItemType Directory -Force Models | Out-Null
foreach ($model in $models) {
    if (Test-Path "Models\$model") { continue }
    $from = [IO.File]::OpenRead("$PSScriptRoot\$tinyasr\models\$model.gz")
    $to = [IO.File]::Create("$PSScriptRoot\Models\$model.part")
    $unzip = New-Object IO.Compression.GZipStream $from, ([IO.Compression.CompressionMode]::Decompress)
    try { $unzip.CopyTo($to) } finally { $unzip.Dispose(); $to.Dispose(); $from.Dispose() }
    Move-Item "Models\$model.part" "Models\$model"
}

Invoke-Tool cargo build --release

$app = "$PSScriptRoot\dist\Ovoz"
New-Item -ItemType Directory -Force "$app\Models" | Out-Null
Copy-Item target\release\Ovoz.exe, ..\LICENSE $app -Force
Copy-Item Models\* "$app\Models" -Force

# The program's icon. No resource compiler is needed this way.
Invoke-Tool target\release\ovoz-cli.exe --write-icon target\ovoz.ico
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
public static class OvozIcon {
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr BeginUpdateResource(string file, bool deleteOld);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool UpdateResource(IntPtr update, IntPtr type, IntPtr name, ushort language, byte[] data, int size);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool EndUpdateResource(IntPtr update, bool discard);

    public static void Set(string exe, string ico) {
        byte[] file = File.ReadAllBytes(ico);
        int count = BitConverter.ToUInt16(file, 4);
        IntPtr update = BeginUpdateResource(exe, false);
        if (update == IntPtr.Zero) throw new Win32Exception();
        var group = new MemoryStream();
        group.Write(file, 0, 6);
        for (int i = 0; i < count; i++) {
            int entry = 6 + 16 * i, size = BitConverter.ToInt32(file, entry + 8);
            byte[] image = new byte[size];
            Array.Copy(file, BitConverter.ToInt32(file, entry + 12), image, 0, size);
            if (!UpdateResource(update, (IntPtr)3, (IntPtr)(i + 1), 0, image, size)) throw new Win32Exception();
            group.Write(file, entry, 12);
            group.Write(BitConverter.GetBytes((ushort)(i + 1)), 0, 2);
        }
        if (!UpdateResource(update, (IntPtr)14, (IntPtr)1, 0, group.ToArray(), (int)group.Length)) throw new Win32Exception();
        if (!EndUpdateResource(update, false)) throw new Win32Exception();
    }
}
'@
[OvozIcon]::Set("$app\Ovoz.exe", "$PSScriptRoot\target\ovoz.ico")
Write-Host "Built: $app"
if ($NoInstall) { return }

$target = "$env:LOCALAPPDATA\Programs\Ovoz"
Get-Process Ovoz -ErrorAction SilentlyContinue | Where-Object Path -eq "$target\Ovoz.exe" | Stop-Process -PassThru | Wait-Process
New-Item -ItemType Directory -Force $target | Out-Null
Copy-Item "$app\*" $target -Recurse -Force
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Ovoz.lnk")
$shortcut.TargetPath = "$target\Ovoz.exe"
$shortcut.Save()
Write-Host "Installed: $target\Ovoz.exe (and a shortcut in the Start menu)"

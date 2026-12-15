param(
  [Parameter(Mandatory = $true)][string]$AppExe,
  [Parameter(Mandatory = $true)][string]$OutDir
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NativeWin {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT rect);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT point);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hWnd, int X, int Y, int W, int H, bool repaint);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[NativeWin]::SetProcessDPIAware() | Out-Null

$appName = [IO.Path]::GetFileNameWithoutExtension($AppExe)
$appHome = Join-Path $env:APPDATA "io.github.clash-verge-rev.clash-verge-nsh"
$verge = Join-Path $appHome "verge.yaml"

function Stop-App {
  Get-Process -Name $appName -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 700
}

function Patch-Theme([string]$mode) {
  New-Item -ItemType Directory -Force -Path $appHome | Out-Null
  if (Test-Path $verge) {
    $text = Get-Content -Raw $verge
    if ($text -match "(?m)^theme_mode:") {
      $text = [regex]::Replace($text, "(?m)^theme_mode:.*$", "theme_mode: $mode")
    } else {
      $text = $text.TrimEnd() + "`ntheme_mode: $mode`n"
    }
    Set-Content -Path $verge -Value $text -NoNewline
  } else {
    Set-Content -Path $verge -Value "theme_mode: $mode`n" -NoNewline
  }
}

function Start-App {
  Start-Process -FilePath $AppExe | Out-Null
  for ($i = 0; $i -lt 80; $i++) {
    Start-Sleep -Milliseconds 500
    $proc = Get-Process -Name $appName -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero } | Select-Object -First 1
    if ($proc) { return $proc }
  }
  throw "the app's window did not appear"
}

function Capture([IntPtr]$handle, [string]$file) {
  [NativeWin]::MoveWindow($handle, 0, 0, 1000, 680, $true) | Out-Null
  [NativeWin]::SetForegroundWindow($handle) | Out-Null
  Start-Sleep -Milliseconds 1200
  $rect = New-Object NativeWin+RECT
  [NativeWin]::GetClientRect($handle, [ref]$rect) | Out-Null
  $origin = New-Object NativeWin+POINT
  $origin.X = 0
  $origin.Y = 0
  [NativeWin]::ClientToScreen($handle, [ref]$origin) | Out-Null
  $w = $rect.Right - $rect.Left
  $h = $rect.Bottom - $rect.Top
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($origin.X, $origin.Y, 0, 0, (New-Object System.Drawing.Size $w, $h))
  $path = Join-Path $OutDir $file
  $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose()
  $bmp.Dispose()
  Write-Host "shot $file (${w}x${h})"
}

try {
  Stop-App
  if (Test-Path $appHome) { Remove-Item -Recurse -Force $appHome }
  $proc = Start-App
  Start-Sleep -Seconds 3
  Stop-App

  Patch-Theme "light"
  $proc = Start-App
  Start-Sleep -Seconds 3
  Capture $proc.MainWindowHandle "windows-light.png"
  Stop-App

  Patch-Theme "dark"
  $proc = Start-App
  Start-Sleep -Seconds 3
  Capture $proc.MainWindowHandle "windows-dark.png"
} finally {
  Stop-App
}

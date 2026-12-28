# Checks that need a real mouse, and measurements, on the built Windows app.
# It moves the mouse for a few seconds: do not touch it while this runs.
#
# Usage: npm run app:build, then powershell -File e2e/desktop.ps1
$ErrorActionPreference = 'Stop'
if (Get-Process frost-launcher -ErrorAction SilentlyContinue) { throw 'Close the running launcher first: only one can run at a time.' }
Add-Type -AssemblyName System.Drawing
$launcher = Split-Path -Parent $PSScriptRoot
$executable = Join-Path $launcher 'src-tauri\target\release\frost-launcher.exe'
$output = Join-Path $launcher 'e2e\output\desktop'
Remove-Item -Recurse -Force $output -ErrorAction SilentlyContinue
$env:FROST_LAUNCHER_HOME = Join-Path $output 'home'
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $output 'webview'

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Desktop {
	[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
	[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string type, string title);
	[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
	[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
	[DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
	[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
	[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
	[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
	[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
	[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
	[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr a, IntPtr b);
	public static Rect Area(IntPtr window) { Rect rect; GetWindowRect(window, out rect); return rect; }
	public static void Button(bool down) { mouse_event(down ? 2u : 4u, 0, 0, 0, UIntPtr.Zero); }
}
'@

function Find-Launcher {
	$window = [Desktop]::FindWindow('Tauri Window', 'Frost Launcher')
	if ($window -ne [IntPtr]::Zero -and [Desktop]::IsWindowVisible($window)) { $window }
}

# Time from starting the process to a visible window with its page loaded.
function Start-Launcher {
	$watch = [Diagnostics.Stopwatch]::StartNew()
	$script:process = Start-Process $executable -PassThru
	while (-not ($script:window = Find-Launcher)) {
		if ($watch.ElapsedMilliseconds -gt 30000) { throw 'the window did not open' }
		Start-Sleep -Milliseconds 5
	}
	$watch.ElapsedMilliseconds
}

function Stop-Launcher {
	# Not CloseMainWindow: it can pick the hidden window of the single-instance plugin.
	[Desktop]::PostMessage($script:window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
	if (-not $script:process.WaitForExit(8000)) {
		$script:process.Kill()
		throw 'the launcher did not close'
	}
}

function Get-Tree {
	$all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
	$ids = @($script:process.Id)
	for ($i = 0; $i -lt $ids.Count; $i++) {
		$ids += @($all | Where-Object { $_.ParentProcessId -eq $ids[$i] } | ForEach-Object ProcessId)
	}
	Get-Process -Id $ids -ErrorAction SilentlyContinue
}

# Windows can have animations turned off, and the launcher follows that. Measuring
# needs a known state, so it is written to this test's own database.
function Set-Motion([string]$reduced) {
	$env:FROST_TEST_REDUCED = $reduced
	node --no-warnings -e "const {DatabaseSync}=require('node:sqlite');const d=new DatabaseSync(process.env.FROST_LAUNCHER_HOME+'/launcher.db');d.prepare('INSERT OR REPLACE INTO settings(key,value) VALUES(?,?)').run('reduced_motion',JSON.stringify(process.env.FROST_TEST_REDUCED))"
	if ($LASTEXITCODE) { throw 'could not set the motion setting' }
}

# Whether the launcher's own picture changes within a second. Nothing is saved.
function Test-Moving {
	$area = [Desktop]::Area($script:window)
	$shots = 1..2 | ForEach-Object {
		$image = New-Object Drawing.Bitmap 600, 160
		$graphics = [Drawing.Graphics]::FromImage($image)
		$graphics.CopyFromScreen($area.Left + 280, $area.Top + 60, 0, 0, $image.Size)
		$stream = New-Object IO.MemoryStream
		$image.Save($stream, [Drawing.Imaging.ImageFormat]::Bmp)
		$graphics.Dispose(); $image.Dispose()
		[Convert]::ToBase64String($stream.ToArray())
		Start-Sleep -Seconds 1
	}
	$shots[0] -ne $shots[1]
}

function Measure-Launcher([string]$label) {
	$seconds = 30
	$before = (Get-Tree | Measure-Object -Property CPU -Sum).Sum
	Start-Sleep -Seconds $seconds
	$tree = Get-Tree
	$used = ($tree | Measure-Object -Property CPU -Sum).Sum - $before
	$own = ($tree | Where-Object Id -eq $script:process.Id).PrivateMemorySize64 / 1MB
	$total = ($tree | Measure-Object -Property PrivateMemorySize64 -Sum).Sum / 1MB
	$focused = [Desktop]::GetForegroundWindow() -eq $script:window
	'{0,-20} focused={1,-5} minimized={2,-5} processes={3} private memory={4:N0} MB (launcher itself {5:N0} MB) CPU={6:N2}% of one core' -f `
		$label, $focused, [Desktop]::IsIconic($script:window), @($tree).Count, $total, $own, (100 * $used / $seconds)
}

function Move-Mouse([int]$fromX, [int]$fromY, [int]$byX, [int]$byY) {
	[Desktop]::SetCursorPos($fromX, $fromY) | Out-Null
	Start-Sleep -Milliseconds 120
	[Desktop]::Button($true)
	Start-Sleep -Milliseconds 300 # the page asks Windows to start the move, which takes a moment
	for ($part = 1; $part -le 10; $part++) {
		Start-Sleep -Milliseconds 25
		[Desktop]::SetCursorPos($fromX + $byX * $part / 10, $fromY + $byY * $part / 10) | Out-Null
	}
	Start-Sleep -Milliseconds 120
	[Desktop]::Button($false)
	Start-Sleep -Milliseconds 400
}

function Assert-That([string]$name, [bool]$condition, [string]$detail) {
	if (-not $condition) { $script:failed = $true }
	'{0,-5} {1} ({2})' -f $(if ($condition) { 'ok' } else { 'FAIL' }), $name, $detail
}

'Start, first run (new browser profile): {0} ms' -f (Start-Launcher)
Start-Sleep -Seconds 2
Stop-Launcher
$starts = 1..5 | ForEach-Object { Start-Launcher; Start-Sleep -Seconds 1; Stop-Launcher; Start-Sleep -Milliseconds 500 }
'Start, next five runs: {0} ms' -f ($starts -join ', ')

Start-Launcher | Out-Null
Start-Sleep -Seconds 2
$area = [Desktop]::Area($window)
$titleX = $area.Left + 600
$titleY = $area.Top + 16

Move-Mouse $titleX $titleY 60 25
$moved = [Desktop]::Area($window)
Assert-That 'dragging the title bar moves the window' ($moved.Left - $area.Left -eq 60 -and $moved.Top - $area.Top -eq 25) `
	"$($area.Left),$($area.Top) to $($moved.Left),$($moved.Top)"

Move-Mouse ($moved.Left + 2) ($moved.Top + 300) 80 0
$sized = [Desktop]::Area($window)
Assert-That 'dragging an edge resizes the window' ($sized.Left -gt $moved.Left + 40 -and $sized.Right -eq $moved.Right) `
	"width $($moved.Right - $moved.Left) to $($sized.Right - $sized.Left)"

Move-Mouse ($sized.Left + 2) ($sized.Top + 300) 600 0
$small = [Desktop]::Area($window)
Assert-That 'the window stops at its minimum width' ($small.Right - $small.Left -ge 940) "width $($small.Right - $small.Left)"

[Desktop]::SetCursorPos($small.Left + 450, $small.Top + 16) | Out-Null
foreach ($click in 1, 2) { [Desktop]::Button($true); [Desktop]::Button($false); Start-Sleep -Milliseconds 60 }
Start-Sleep -Milliseconds 600
Assert-That 'double-clicking the title bar maximizes' ([Desktop]::IsZoomed($window)) ''
$screen = [Desktop]::Area($window)
[Desktop]::ShowWindow($window, 9) | Out-Null
Start-Sleep -Milliseconds 400

$second = Start-Process $executable -PassThru
$quit = $second.WaitForExit(8000)
Assert-That 'a second launcher hands over to the first' ($quit -and @(Get-Process frost-launcher).Count -eq 1) ''

Stop-Launcher

foreach ($reduced in 'on', 'off') {
	Set-Motion $reduced
	Start-Launcher | Out-Null
	Start-Sleep -Seconds 8
	$moving = Test-Moving
	Assert-That "reduced motion $reduced" ($moving -eq ($reduced -eq 'off')) "picture moving: $moving"
	1..2 | ForEach-Object { Measure-Launcher $(if ($moving) { 'Home, snow falling' } else { 'Home, still' }) }
	if ($reduced -eq 'off') {
		[Desktop]::ShowWindow($window, 6) | Out-Null
		Start-Sleep -Seconds 3
		1..2 | ForEach-Object { Measure-Launcher 'Minimized' }
	}
	Stop-Launcher
}
if ($failed) { exit 1 }

# Clicks into the window of a program without moving the real mouse. Used by launch.mjs.
# X and Y are parts of the window's inner size: 0.5 0.5 is the middle.
param(
	[Parameter(Mandatory)][int]$ProcessId,
	[Parameter(Mandatory)][double]$X,
	[Parameter(Mandatory)][double]$Y
)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Frost -Name Window -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rect);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
'@
$window = (Get-Process -Id $ProcessId).MainWindowHandle
if ($window -eq [IntPtr]::Zero) { throw "process $ProcessId has no window" }
$rect = New-Object Frost.Window+Rect
[void][Frost.Window]::GetClientRect($window, [ref]$rect)
$left = [int]($rect.Right * $X)
$top = [int]($rect.Bottom * $Y)
$point = [IntPtr](($top -shl 16) -bor $left)
# WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP
foreach ($step in @(@(0x200, 0), @(0x201, 1), @(0x202, 0))) {
	[void][Frost.Window]::PostMessage($window, $step[0], [IntPtr]$step[1], $point)
	Start-Sleep -Milliseconds 150
}
Write-Output "clicked $left,$top of $($rect.Right)x$($rect.Bottom)"

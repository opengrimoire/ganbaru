# Starts the app and the preview test on a Windows desktop and saves pictures and logs.
param(
    [Parameter(Mandatory)] [string] $Target,
    [Parameter(Mandatory)] [string] $Vault,
    [Parameter(Mandatory)] [string] $Results
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force $Results | Out-Null

function Save-Screen([string] $Name) {
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $picture = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($picture)
    try {
        $graphics.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
        $picture.Save((Join-Path $Results "$Name.png"))
    } catch {
        "no picture of ${Name}: $_" | Tee-Object -Append (Join-Path $Results 'summary.txt')
    } finally {
        $graphics.Dispose()
        $picture.Dispose()
    }
}

function Start-Logged([string] $Name, [string] $Program, [string[]] $Arguments) {
    $process = Start-Process $Program -ArgumentList $Arguments -PassThru `
        -RedirectStandardOutput (Join-Path $Results "$Name.out.log") `
        -RedirectStandardError (Join-Path $Results "$Name.err.log")
    # The handle must be read while the process runs, or the exit code is lost.
    $null = $process.Handle
    $process
}

function Add-Summary([string] $Line) {
    $Line | Tee-Object -Append (Join-Path $Results 'summary.txt')
}

Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion |
    Out-File (Join-Path $Results 'display.txt')

$app = Start-Logged 'app' (Join-Path $Target 'release\ganbaru-gpui.exe') @('--vault', $Vault)
Start-Sleep 20
Save-Screen 'app'
if ($app.HasExited) {
    Add-Summary "app: ended early with code $($app.ExitCode)"
} else {
    $app.Refresh()
    Add-Summary "app: runs, window '$($app.MainWindowTitle)', private memory $([math]::Round($app.PrivateMemorySize64 / 1MB)) MB"
    $closed = $app.CloseMainWindow()
    $ended = $app.WaitForExit(15000)
    Add-Summary "app: close accepted $closed, ended $ended, code $(if ($ended) { $app.ExitCode })"
    if (-not $ended) { $app.Kill() }
}

$preview = Start-Logged 'preview' (Join-Path $Target 'debug\preview-windows-test.exe') `
    @((Join-Path $Results 'preview.json'), '15')
for ($second = 0; $second -lt 60 -and -not $preview.HasExited; $second += 1) {
    Start-Sleep 1
    if (Test-Path (Join-Path $Results 'preview.json')) { break }
}
Save-Screen 'preview'
$ended = $preview.WaitForExit(60000)
Add-Summary "preview: ended $ended, code $(if ($ended) { $preview.ExitCode })"
if (-not $ended) { $preview.Kill() }
Get-ChildItem -Recurse (Join-Path $Results '*') | Select-Object Name, Length

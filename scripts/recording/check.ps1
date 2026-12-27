# Windows PowerShell 5.1 / PowerShell 7
param([switch]$Scroll, [switch]$Panel, [switch]$Window, [switch]$AutoScroll, [switch]$Release)
$ErrorActionPreference = 'Stop'
$manifest = Join-Path $PSScriptRoot '..\..\src-tauri\Cargo.toml'
if (@($Panel, $Scroll, $Window, $AutoScroll | Where-Object { $_.IsPresent }).Count -gt 1) { throw 'Select one test at a time.' }
$webview = $Panel -or $AutoScroll
$target = @('--lib')
if ($webview) { $target = @('--features', 'webview-test', '--test', 'webview') }
if ($Release) { $target += '--release' }
# Capture the exact artifact before showing the pattern. A second Cargo invocation
# can spend the lifetime of the window waiting on a build lock or rebuilding.
$name = if ($webview) { 'webview' } else { 'pasharu_lib' }
$executables = @(& cargo test @target --locked --manifest-path $manifest --no-run --message-format=json-render-diagnostics |
    Where-Object { $_ -match '"executable":"[^"]+' } |
    ForEach-Object { ConvertFrom-Json -InputObject $_ } |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.target.name -eq $name } |
    ForEach-Object { $_.executable })
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($executables.Count -ne 1 -or !(Test-Path -LiteralPath $executables[0] -PathType Leaf)) {
    throw "Cargo did not build exactly one $name test executable."
}
$executable = $executables[0]

$ProgressPreference = 'SilentlyContinue'
if (Get-Process -Name LogonUI -ErrorAction SilentlyContinue) { throw 'Unlock the test desktop first.' }
# Windows PowerShell 5.1 keeps Add-Type classes for the life of the shell.
if (-not ('PasharuPattern' -as [type])) {
Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing -TypeDefinition @'
using System;
using System.Threading;
using System.Windows.Forms;
using System.Drawing;
using System.Runtime.InteropServices;
public sealed class PasharuPattern : Form {
    public static bool ScrollTest;
    public static bool WindowTest;
    public static bool AutoTest;
    int offset;
    Form cover;
    Bitmap rows;
    static PasharuPattern pattern;
    static ManualResetEvent ready = new ManualResetEvent(false);
    static Thread thread;
    System.Windows.Forms.Timer timer = new System.Windows.Forms.Timer();
    int count;
    bool signalled;
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("dwmapi.dll")] static extern int DwmFlush();
    protected override bool ShowWithoutActivation { get { return true; } }
    public PasharuPattern() {
        Text = ScrollTest ? "Pasharu Scroll Fixture" : "Pasharu Recording Fixture";
        if (WindowTest) Text = "Pasharu Window Fixture";
        if (AutoTest) Text = "Pasharu Auto Scroll Fixture";
        TopMost = true;
        FormBorderStyle = FormBorderStyle.None;
        AutoScaleMode = AutoScaleMode.None;
        DoubleBuffered = true;
        StartPosition = FormStartPosition.Manual;
        Bounds = new Rectangle(80, 100, 560, 360);
        // Keep the wheel target away from the terminal that launches the test.
        if (AutoTest) {
            var work = Screen.PrimaryScreen.WorkingArea;
            Left = Math.Max(work.Left, work.Right - Width - 60);
        }
        if (WindowTest) {
            cover = new Form { TopMost = true, FormBorderStyle = FormBorderStyle.None,
                BackColor = Color.Magenta, StartPosition = FormStartPosition.Manual,
                Bounds = new Rectangle(95, 110, 350, 110) };
            Shown += delegate { cover.Show(this); };
            timer.Tick += delegate { if (count % 5 == 0) Left = 80 + (count * 5) % 231; };
        }
        if (ScrollTest) {
            rows = new Bitmap(560, 360 + 48 * 40);
            for (int y = 0; y < rows.Height; y++)
                for (int x = 0; x < rows.Width; x++)
                    rows.SetPixel(x,y,Color.FromArgb((17*x + 13*y*(x%17+1) + y/13) & 255,
                                                    (x^y) & 255, (y>>2) & 255));
        }
        timer.Interval = ScrollTest ? 450 : 30;
        // WebView2 can take longer to start on a busy test machine. AutoTest only moves on wheel input.
        timer.Tick += delegate { count++; if (count > (AutoTest ? 160 : ScrollTest ? 40 : 900)) Close(); else Invalidate(); };
        timer.Start();
    }
    protected override void OnMouseWheel(MouseEventArgs e) {
        if (!AutoTest || e.Delta >= 0) return;
        offset = Math.Min(301, offset + 72);
        Invalidate();
    }
    // The second window recording signals the fixture after its first frame and again at 1 s.
    protected override void WndProc(ref Message message) {
        if (WindowTest && message.Msg == 0x8000 + 42) {
            if (message.WParam == IntPtr.Zero) ClientSize = new Size(480, 480);
            else WindowState = FormWindowState.Minimized;
            return;
        }
        base.WndProc(ref message);
    }
    void SignalAfterPaint() {
        if (signalled) return;
        signalled = true;
        // OnPaint still draws into a back buffer. Wait until composition has
        // completed before allowing the test to inspect the visible pixels.
        BeginInvoke(new Action(() => { DwmFlush(); ready.Set(); }));
    }
    protected override void OnPaint(PaintEventArgs e) {
        if (ScrollTest) {
            e.Graphics.DrawImageUnscaled(rows, 0, AutoTest ? -offset : -48 * count);
            if (count >= 1) SignalAfterPaint();
            return;
        }
        e.Graphics.Clear(Color.FromArgb(225, 35, 25));
        using (var blue = new SolidBrush(Color.FromArgb(20, 40, 205))) {
            e.Graphics.FillRectangle(blue, 0, ClientSize.Height / 2, ClientSize.Width, ClientSize.Height);
        }
        e.Graphics.FillRectangle(Brushes.LimeGreen, ClientSize.Width / 2 - 10 + (int)(130*Math.Sin(count / 7.0)), ClientSize.Height / 2 - 80, 20, 160);
        if (count >= 4) SignalAfterPaint();
    }
    public static void StartPattern() {
        ready.Reset();
        thread = new Thread((ThreadStart)delegate {
            SetThreadDpiAwarenessContext(new IntPtr(-4));
            pattern = new PasharuPattern();
            Application.Run(pattern);
        });
        thread.IsBackground = true;
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        if (!ready.WaitOne(5000)) throw new Exception("Pattern display timeout");
    }
    public static void EndPattern() {
        if (pattern != null && !pattern.IsDisposed) pattern.BeginInvoke(new Action(pattern.Close));
        thread.Join(3000);
    }
}
'@
}

$previous = $env:PASHARU_TEST_PATTERN_PID
$previousPanel = $env:PASHARU_TEST_PANEL
try {
    [PasharuPattern]::ScrollTest = $Scroll -or $AutoScroll
    [PasharuPattern]::AutoTest = $AutoScroll.IsPresent
    [PasharuPattern]::WindowTest = $Window.IsPresent
    [PasharuPattern]::StartPattern()
    $env:PASHARU_TEST_PATTERN_PID = [string]$PID
    $test = if ($Scroll) { 'scroll::strip::tests::screen_fixture' } else { 'recording::worker::tests::screen_fixture' }
    if ($Window) { $test = 'recording::worker::tests::window_screen_fixture' }
    if ($webview) {
        $env:PASHARU_TEST_PANEL = if ($AutoScroll) { 'auto' } else { '1' }
        & $executable
    } else {
        & $executable $test --exact --ignored --nocapture
    }
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    [PasharuPattern]::EndPattern()
    $env:PASHARU_TEST_PATTERN_PID = $previous
    $env:PASHARU_TEST_PANEL = $previousPanel
}

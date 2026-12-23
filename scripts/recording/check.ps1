# Windows PowerShell 5.1 / PowerShell 7
$ErrorActionPreference = 'Stop'
$manifest = Join-Path $PSScriptRoot '..\..\src-tauri\Cargo.toml'
& cargo test --lib --locked --manifest-path $manifest --no-run
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$ProgressPreference = 'SilentlyContinue'
if (Get-Process -Name LogonUI -ErrorAction SilentlyContinue) { throw 'Unlock the test desktop first.' }
Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing -TypeDefinition @'
using System;
using System.Threading;
using System.Windows.Forms;
using System.Drawing;
using System.Runtime.InteropServices;
public sealed class PasharuPattern : Form {
    static PasharuPattern pattern;
    static ManualResetEvent ready = new ManualResetEvent(false);
    static Thread thread;
    System.Windows.Forms.Timer timer = new System.Windows.Forms.Timer();
    int count;
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    protected override bool ShowWithoutActivation { get { return true; } }
    public PasharuPattern() {
        Text = "Pasharu Recording Fixture";
        TopMost = true;
        FormBorderStyle = FormBorderStyle.None;
        AutoScaleMode = AutoScaleMode.None;
        DoubleBuffered = true;
        StartPosition = FormStartPosition.Manual;
        Bounds = new Rectangle(80, 100, 560, 360);
        timer.Interval = 30;
        timer.Tick += delegate { count++; if (count > 900) Close(); else Invalidate(); };
        timer.Start();
    }
    protected override void OnPaint(PaintEventArgs e) {
        e.Graphics.Clear(Color.FromArgb(225, 35, 25));
        using (var blue = new SolidBrush(Color.FromArgb(20, 40, 205))) {
            e.Graphics.FillRectangle(blue, 0, ClientSize.Height / 2, ClientSize.Width, ClientSize.Height);
        }
        e.Graphics.FillRectangle(Brushes.LimeGreen, ClientSize.Width / 2 - 10 + (int)(130*Math.Sin(count / 7.0)), ClientSize.Height / 2 - 80, 20, 160);
        if (count >= 4) ready.Set();
    }
    public static void StartPattern() {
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

$previous = $env:PASHARU_TEST_PATTERN_PID
try {
    [PasharuPattern]::StartPattern()
    $env:PASHARU_TEST_PATTERN_PID = [string]$PID
    & cargo test --manifest-path $manifest --lib --locked recording::worker::tests::screen_fixture -- --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    [PasharuPattern]::EndPattern()
    $env:PASHARU_TEST_PATTERN_PID = $previous
}

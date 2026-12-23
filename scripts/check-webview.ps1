# Windows PowerShell 5.1 / PowerShell 7. Run pnpm build first.
$ErrorActionPreference = 'Stop'
$manifest = Join-Path $PSScriptRoot '..\src-tauri\Cargo.toml'
$common = @('--lib', '--locked', '--manifest-path', $manifest, '--features', 'tauri/custom-protocol',
            '--message-format=json-render-diagnostics')

# Tauri links its Common Controls v6 manifest into application binaries only.
# Use the same resource in the test executable so TaskDialogIndirect can load.
$build = & cargo test --no-run @common
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$script = $build | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
    $_.reason -eq 'build-script-executed' -and $_.out_dir -like '*\build\pasharu-*\out'
} | Select-Object -Last 1
$resource = Join-Path $script.out_dir 'resource.lib'
if (!(Test-Path -LiteralPath $resource)) { throw 'Tauri application manifest missing.' }

$build = & cargo rustc --profile test @common -- --cfg webview_test -C "link-arg=$resource"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$artifact = $build | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
    $_.executable -and $_.target.name -eq 'pasharu_lib' -and $_.profile.test
} | Select-Object -Last 1
if (!$artifact) { throw 'Test executable missing.' }
$exe = $artifact.executable
$case = 'webview_test::webview_fixture'
$cases = & $exe --list --ignored --exact $case
if ($LASTEXITCODE -ne 0 -or $cases -notcontains "${case}: test") { throw 'WebView2 test missing.' }
& $exe --ignored --exact $case --nocapture
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

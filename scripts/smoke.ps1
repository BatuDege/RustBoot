param([string]$Qemu = "$PSScriptRoot\..\target\vm\qemu")
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\.."
$dir = New-Item -ItemType Directory -Force "$root\target\vm\smoke"
New-Item -ItemType Directory -Force "$dir\esp\EFI\BOOT" | Out-Null
Copy-Item "$root\target\x86_64-unknown-uefi\release\bootloader.efi" "$dir\esp\EFI\BOOT\BOOTX64.EFI"
Copy-Item "$Qemu\share\edk2-x86_64-code.fd" "$dir\code.fd"
Copy-Item "$Qemu\share\edk2-i386-vars.fd" "$dir\vars.fd"
$p = New-Object System.Diagnostics.Process
$p.StartInfo.FileName = (Resolve-Path "$Qemu\qemu-system-x86_64.exe").Path
$p.StartInfo.WorkingDirectory = $dir.FullName
$p.StartInfo.UseShellExecute = $false
$p.StartInfo.CreateNoWindow = $true
$p.StartInfo.RedirectStandardInput = $true
$p.StartInfo.RedirectStandardOutput = $true
$p.StartInfo.Arguments = '-machine q35 -accel tcg -m 256 -net none -display none -monitor stdio -serial file:serial.log -drive if=pflash,unit=0,format=raw,readonly=on,file=code.fd -drive if=pflash,unit=1,format=raw,file=vars.fd -drive format=raw,file=fat:rw:esp'
[void]$p.Start()
$out = $p.StandardOutput.ReadToEndAsync()
try {
    Start-Sleep -Seconds 10
    foreach ($cmd in 'screendump menu.ppm','sendkey down','sendkey ret','sendkey x','sendkey esc','quit') {
        if ($p.HasExited) { throw "QEMU failed $($p.ExitCode)" }
        $p.StandardInput.WriteLine($cmd)
        Start-Sleep -Milliseconds 400
    }
    [void]$p.WaitForExit(3000)
} finally {
    if (!$p.HasExited) { $p.Kill() }
    $p.Dispose()
}
$log = Get-Content -Raw "$dir\serial.log"
if ($log -notmatch 'RustBoot' -or $log -notmatch 'Tastaturtest - ESC' -or $log -notmatch '(?m)^X\r?$') {
    throw "VM smoke test failed. See $dir\serial.log and menu.ppm"
}
Write-Output 'RustBoot menu and keyboard smoke test passed.'

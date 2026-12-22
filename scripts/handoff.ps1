param([string]$Qemu = "$PSScriptRoot\..\target\vm\qemu")
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."
$root=$PWD
$dir=New-Item -ItemType Directory -Force target/vm/handoff
$Qemu=Resolve-Path $Qemu
cargo build --offline --locked --release -p bootloader --bin bootloader --example fixture --target x86_64-unknown-uefi
if ($LASTEXITCODE) {throw 'Build failed'}
rustc scripts/gpt.rs -o target/vm/gpt.exe
if ($LASTEXITCODE) {throw 'GPT builder failed'}
$bin="$root/target/x86_64-unknown-uefi/release"
New-Item -ItemType Directory -Force "$dir/esp/EFI/BOOT","$dir/esp/EFI/RustBoot" | Out-Null
Copy-Item "$bin/bootloader.efi" "$dir/esp/EFI/RustBoot/bootloader.efi"
foreach($dest in 'BOOT/BOOTX64','win','linux'){Copy-Item "$bin/examples/fixture.efi" "$dir/esp/EFI/$dest.efi"}
@{version=1;timeout_ms=3000;default_entry=0;show_menu=$false;firmware_setup='Y';entries=@(
@{boot_id=0x7771;guid=@(,(42) * 16);path='\EFI\win.efi';name='Windows';hotkey='W'},
@{boot_id=0x7772;guid=@(,(42) * 16);path='\EFI\linux.efi';name='Linux';hotkey='X'}
)} | ConvertTo-Json -Depth 6 | Set-Content -Encoding ascii "$dir/esp/EFI/RustBoot/config.json"
Push-Location $dir
& "$Qemu/qemu-img.exe" convert -O raw fat:floppy:ro:esp fat.img
if ($LASTEXITCODE) {throw 'FAT conversion failed'}
../gpt.exe
if ($LASTEXITCODE) {throw 'GPT generation failed'}
Pop-Location
foreach ($hot in $false,$true) {
Copy-Item "$Qemu\share\edk2-i386-vars.fd" "$dir\vars.fd"
Copy-Item "$Qemu/share/edk2-x86_64-code.fd" "$dir/code.fd"
$p=New-Object System.Diagnostics.Process
$p.StartInfo.FileName="$Qemu\qemu-system-x86_64.exe"
$p.StartInfo.WorkingDirectory=$dir.FullName
$p.StartInfo.UseShellExecute=$false
$p.StartInfo.CreateNoWindow=$true
$p.StartInfo.RedirectStandardInput=$true
$p.StartInfo.RedirectStandardOutput=$true
$p.StartInfo.Arguments='-machine q35 -accel tcg -m 256 -net none -display none -monitor stdio -serial file:serial.log -drive if=pflash,unit=0,format=raw,readonly=on,file=code.fd -drive if=pflash,unit=1,format=raw,file=vars.fd -drive format=raw,file=test.img,snapshot=on'
[void]$p.Start()
$out=$p.StandardOutput.ReadToEndAsync()
try {
for($i=0;$i -lt 100;$i++){
Start-Sleep -Milliseconds 150
if((Get-Content "$dir/serial.log" -Raw) -match 'BdsDxe: loading'){break}}
if($hot){$p.StandardInput.WriteLine('sendkey x 3500')}
Start-Sleep -Seconds 5
$p.StandardInput.WriteLine('quit')
Start-Sleep -Milliseconds 300
} finally {if(!$p.HasExited){$p.Kill()}}
$expected = if ($hot) {'LINUX'} else {'WINDOWS'}
if ((Get-Content "$dir/serial.log" -Raw) -notmatch "HANDOFF $expected") {throw "Missing handoff to $expected"}
Write-Output "Passed: $expected"
}
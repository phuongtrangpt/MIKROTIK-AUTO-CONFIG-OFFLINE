#Requires -Version 5.1
<#
  Chạy thử MAC-Telnet trên router thật cắm cáp trực tiếp (Giai đoạn 1).
  Chỉ dùng cho router thử đã reset No Default Configuration và đã đặt mật khẩu admin.

  Ví dụ:
    .\tests\router\spike.ps1 check -RouterMac 48:A9:8A:00:00:00
    .\tests\router\spike.ps1 execute-test -RouterMac ...
    .\tests\router\spike.ps1 bridge-test -RouterMac ... -Port ether2
    .\tests\router\spike.ps1 device-mode -RouterMac ...
#>
param(
    [Parameter(Mandatory)][ValidateSet('check', 'execute-test', 'bridge-test', 'device-mode')][string]$Command,
    [Parameter(Mandatory)][string]$RouterMac,
    [string]$Port,
    [string]$Adapter,
    [ValidateSet('fetch=yes scheduler=yes', 'mode=home')][string]$Set = 'fetch=yes scheduler=yes',
    [string]$User = 'admin'
)
$ErrorActionPreference = 'Stop'
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$wired = @(Get-NetAdapter -Physical | Where-Object { $_.Status -eq 'Up' -and $_.PhysicalMediaType -eq '802.3' })
if ($Adapter) { $wired = @($wired | Where-Object Name -eq $Adapter) }
if ($wired.Count -ne 1) {
    Write-Host 'Cần đúng một card mạng dây đang cắm. Các card dây đang hoạt động:'
    $wired | Format-Table Name, InterfaceDescription, MacAddress
    throw 'Chọn card bằng tham số -Adapter "<tên>".'
}
$address = Get-NetIPAddress -InterfaceIndex $wired[0].ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue |
    Select-Object -First 1 -ExpandProperty IPAddress
if (-not $address) { throw 'Card mạng chưa có địa chỉ IPv4; chờ Windows tự cấp 169.254.x.x rồi chạy lại.' }

if ($Command -ne 'check') {
    Write-Host "Lệnh '$Command' sẽ thay đổi cấu hình router $RouterMac."
    if ((Read-Host 'Gõ DONG Y để tiếp tục') -cne 'DONG Y') { throw 'Đã hủy.' }
}
if ($Command -eq 'bridge-test' -and -not $Port) { throw 'bridge-test cần -Port (cổng router đang cắm, ví dụ ether2).' }

$arguments = @($Command, '--bind', $address, '--local-mac', $wired[0].MacAddress, '--router-mac', $RouterMac, '--user', $User)
if ($Port) { $arguments += @('--port', $Port) }
if ($Command -eq 'device-mode') { $arguments += @('--set', $Set) }

$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
$root = Split-Path (Split-Path $PSScriptRoot)
Write-Host "Card: $($wired[0].Name) ($address). Nếu Windows Firewall hỏi, hãy cho phép."
cargo run --quiet --release --manifest-path "$root\src-tauri\routeros\Cargo.toml" --example mactelnet_spike -- @arguments
exit $LASTEXITCODE

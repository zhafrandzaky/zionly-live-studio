# Membuka jendela chat mengambang di atas bidang hijau, lalu membaca warna layarnya.
# Pakai: uji-jendela-mengambang.ps1 <zionly-live-studio.exe> <foto.png>
# Menimpa proyek yang tersimpan, jadi hanya untuk komputer uji.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Photo)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
  public struct Rect { public int L, T, R, B; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out Rect r);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr w, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
}
'@

function Wait($ms) {
  $end = (Get-Date).AddMilliseconds($ms)
  while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}
function Click($x, $y) {
  [void][Win]::SetCursorPos($x, $y); Wait 200
  [Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Wait 60
  [Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Wait 1000
}
function Shot {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $img = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($img).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $img
}
# Hijau murni 200. Lewat jendela chat dengan latar 20%, hijaunya menjadi sekitar 165.
function Expect($what, $x, $y, $least, $most, [bool]$focused) {
  $img = Shot
  $c = $img.GetPixel($x, $y)
  $img.Save($Photo); $img.Dispose()
  $isFocused = [Win]::GetForegroundWindow() -eq $chat
  Write-Host "$what`: R$($c.R) G$($c.G) B$($c.B), fokus $isFocused"
  if ($isFocused -ne $focused) { throw "$what`: fokus jendela tidak sesuai" }
  if ($c.R -gt 60 -or $c.G -lt $least -or $c.G -gt $most) { throw "$what`: warnanya tidak sesuai" }
}

$dir = Join-Path $env:APPDATA 'zionly-live-studio'
New-Item -ItemType Directory -Force $dir | Out-Null
'{"version":1,"next_id":1,"orientation":"Landscape","scenes":[],"active":0,"audio":[],"settings":{"chat":{"floating":true,"float_opacity":0.2}}}' |
  Set-Content -Encoding ascii (Join-Path $dir 'proyek.json')

$back = New-Object System.Windows.Forms.Form -Property @{
  FormBorderStyle = 'None'; StartPosition = 'Manual'; TopMost = $true; ShowInTaskbar = $false
  BackColor = [System.Drawing.Color]::FromArgb(0, 200, 0); Location = '0,0'; Size = '700,700'
}
$app = Start-Process $Exe -PassThru
try {
  $chat = [IntPtr]::Zero
  for ($i = 0; $i -lt 60 -and $chat -eq [IntPtr]::Zero; $i++) { Wait 1000; $chat = [Win]::FindWindow([NullString]::Value, 'Chat Zionly') }
  if ($chat -eq [IntPtr]::Zero) { throw 'Jendela chat tidak terbuka' }
  Wait 3000
  $back.Show(); Wait 500
  [void][Win]::SetWindowPos($chat, [IntPtr](-1), 100, 100, 0, 0, 1)
  Wait 1500
  $r = New-Object Win+Rect
  [void][Win]::GetWindowRect($chat, [ref]$r)
  Write-Host "Jendela chat: $($r.L),$($r.T) sampai $($r.R),$($r.B)"
  $x = $r.L + 280; $low = $r.B - 60; $menu = $r.T + 238

  Click $x $low
  Expect 'Bidang hijau di sebelahnya' 50 300 200 200 $true
  Expect 'Tembus pandang saat difokuskan' $x $low 140 190 $true
  Click ($r.R - 65) ($r.T + 20)
  Expect 'Menu Atur terbuka' $x $menu 0 60 $true
  Click 600 650
  # Klik itu juga menaikkan bidang hijau ke atas jendela chat.
  [void][Win]::SetWindowPos($chat, [IntPtr](-1), 0, 0, 0, 0, 0x13); Wait 1000
  Expect 'Menu menutup setelah klik di jendela lain' $x $menu 140 190 $false
  Expect 'Tembus pandang saat tidak difokuskan' $x $low 140 190 $false
} finally {
  Get-Content (Join-Path $dir 'aplikasi.log') -ErrorAction SilentlyContinue
  if (-not $app.HasExited) { Stop-Process $app }
  $back.Close()
}

# Real mouse and keyboard for scripts/real-check.mjs: one JSON command per line on stdin, one JSON answer per line.
#   {"c":"move","x":100,"y":200}   {"c":"click","x":..,"y":..,"b":"left|right"}   {"c":"down"} {"c":"up"}
#   {"c":"key","vk":40}            {"c":"type","text":";shrug"}                     {"c":"pos"}
#   {"c":"rect","pid":123,"title":"Deskbud"}   {"c":"fg"}   {"c":"focus","hwnd":..}
# Screen coordinates are physical pixels.
$ErrorActionPreference = "Stop"
Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class RI {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit)] struct UNION { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
  [StructLayout(LayoutKind.Sequential)] struct INPUT { public uint type; public UNION u; }
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int size);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern short VkKeyScanW(char c);
  // a real key press, as a keyboard would send it (with Shift when the layout needs it)
  public static void Press(char c) {
    short v = VkKeyScanW(c); if (v == -1) { Char(c, false); Char(c, true); return; }
    bool shift = (v & 0x100) != 0; ushort k = (ushort)(v & 0xff);
    if (shift) Key(0x10, false);
    Key(k, false); System.Threading.Thread.Sleep(15); Key(k, true);
    if (shift) Key(0x10, true);
  }
  static void Send(INPUT i) { SendInput(1, new[] { i }, Marshal.SizeOf(typeof(INPUT))); }
  public static void Mouse(uint flags, uint data = 0) { var i = new INPUT { type = 0 }; i.u.mi.flags = flags; i.u.mi.data = data; Send(i); }
  public static void Key(ushort vk, bool up) { var i = new INPUT { type = 1 }; i.u.ki.vk = vk; i.u.ki.flags = up ? 2u : 0u; Send(i); }
  public static void Char(char c, bool up) { var i = new INPUT { type = 1 }; i.u.ki.scan = c; i.u.ki.flags = 4u | (up ? 2u : 0u); Send(i); }
  public static string Find(uint pid, string title) {
    var sb = new StringBuilder();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid || !IsWindowVisible(h)) return true;
      var t = new StringBuilder(256); GetWindowText(h, t, 256);
      if (title != "" && t.ToString() != title) return true;
      RECT r; GetWindowRect(h, out r);
      sb.Append(sb.Length > 0 ? "," : "").Append("{\"hwnd\":" + h.ToInt64() + ",\"title\":\"" + t.ToString().Replace("\"", "'") + "\",\"x\":" + r.L + ",\"y\":" + r.T + ",\"w\":" + (r.R - r.L) + ",\"h\":" + (r.B - r.T) + "}");
      return true;
    }, IntPtr.Zero);
    return "[" + sb + "]";
  }
}
"@
[void][RI]::SetProcessDpiAwarenessContext([IntPtr]-4) # per-monitor v2: physical pixels everywhere
while ($null -ne ($line = [Console]::In.ReadLine())) {
  try {
    $m = $line | ConvertFrom-Json
    $out = "true"
    switch ($m.c) {
      "move" { [void][RI]::SetCursorPos([int]$m.x, [int]$m.y) }
      "click" {
        [void][RI]::SetCursorPos([int]$m.x, [int]$m.y); Start-Sleep -Milliseconds 60
        if ($m.b -eq "right") { [RI]::Mouse(0x8); Start-Sleep -Milliseconds 40; [RI]::Mouse(0x10) }
        else { [RI]::Mouse(0x2); Start-Sleep -Milliseconds 40; [RI]::Mouse(0x4) }
      }
      "down" { [RI]::Mouse(0x2) }
      "up" { [RI]::Mouse(0x4) }
      "wheel" { [RI]::Mouse(0x800, [BitConverter]::ToUInt32([BitConverter]::GetBytes([int]$m.d), 0)) } # a negative delta (scroll down) as the DWORD Windows expects
      "key" { [RI]::Key([uint16]$m.vk, $false); Start-Sleep -Milliseconds 20; [RI]::Key([uint16]$m.vk, $true) }
      "type" { foreach ($ch in $m.text.ToCharArray()) { [RI]::Press($ch); Start-Sleep -Milliseconds 40 } }
      "vkeys" {
        foreach ($k in $m.vks) { [RI]::Key([uint16]$k, $false); Start-Sleep -Milliseconds 15; [RI]::Key([uint16]$k, $true); Start-Sleep -Milliseconds 35 }
      }
      "pos" { $p = New-Object RI+POINT; [void][RI]::GetCursorPos([ref]$p); $out = "{`"x`":$($p.X),`"y`":$($p.Y)}" }
      "rect" { $out = [RI]::Find([uint32]$m.pid, [string]$m.title) }
      "fg" { $out = [string][RI]::GetForegroundWindow().ToInt64() }
      "focus" { $out = ([RI]::SetForegroundWindow([IntPtr][long]$m.hwnd)).ToString().ToLower() }
    }
    [Console]::Out.WriteLine("{`"ok`":true,`"v`":$out}")
  } catch {
    [Console]::Out.WriteLine("{`"ok`":false,`"e`":`"$($_.Exception.Message -replace '"', "'")`"}")
  }
  [Console]::Out.Flush()
}

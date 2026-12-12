# Uruchamia program na osobnym, niewidocznym pulpicie: okno dziala jak widoczne, ale nie przejmuje ekranu ani klawiatury.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
public static class HiddenDesktop {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct StartupInfo {
    public int cb; public string reserved, desktop, title;
    public int x, y, w, h, cw, ch, fill, flags; public short show, cbReserved2;
    public IntPtr reserved2, stdin, stdout, stderr;
  }
  [StructLayout(LayoutKind.Sequential)]
  struct ProcessInfo { public IntPtr process, thread; public int pid, tid; }
  [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr mode, int flags, uint access, IntPtr security);
  [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CreateProcess(string app, string cmd, IntPtr pa, IntPtr ta, bool inherit, int flags, IntPtr env, string dir, ref StartupInfo si, out ProcessInfo pi);
  [DllImport("kernel32")] static extern bool GetProcessTimes(IntPtr p, out long created, out long a, out long b, out long c);
  [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
  public static string Start(string exe) {
    IntPtr d = CreateDesktop("zenith-qa", IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
    if (d == IntPtr.Zero) throw new Win32Exception();
    // puste uchwyty wyjscia i brak konsoli, bo inaczej program trzymalby otwarty potok tego skryptu
    var si = new StartupInfo { desktop = "winsta0\\zenith-qa", flags = 0x100 };
    si.cb = Marshal.SizeOf(si);
    ProcessInfo pi;
    if (!CreateProcess(exe, null, IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, null, ref si, out pi)) throw new Win32Exception();
    long created, x;
    GetProcessTimes(pi.process, out created, out x, out x, out x);
    // pulpit znika razem z ostatnim uchwytem, wiec uchwyt zamykamy dopiero, gdy program ma juz wlasny
    System.Threading.Thread.Sleep(1500);
    CloseHandle(pi.process); CloseHandle(pi.thread);
    return pi.pid + " " + (created / 10000.0 - 11644473600000.0).ToString(System.Globalization.CultureInfo.InvariantCulture);
  }
}
'@
[HiddenDesktop]::Start($Exe)

# Monitors for Windows that can be plugged in and unplugged.
#
# Reads a command a line and answers each with the monitors there are, as JSON:
#
#     list
#     plug <device> <x> <y> <width> <height>
#     unplug <device>
#
# The monitors are those of a virtual display driver, which has to be installed
# (see `install-monitors.ps1`). One is unplugged by taking it off the desktop,
# after which there is no such monitor for any program.

$ErrorActionPreference = 'Stop'

Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class Monitors {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Device {
        public int size;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string name;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string description;
        public int state;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string id;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string key;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Mode {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string deviceName;
        public short specVersion, driverVersion, size, driverExtra;
        public int fields, x, y, orientation, fixedOutput;
        public short color, duplex, yResolution, ttOption, collate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string formName;
        public short logPixels;
        public int bitsPerPel, width, height, flags, frequency;
        public int icmMethod, icmIntent, mediaType, ditherType, reserved1, reserved2, panningWidth, panningHeight;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool EnumDisplayDevicesW(string device, int number, ref Device found, int flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool EnumDisplaySettingsExW(string device, int mode, ref Mode found, int flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern int ChangeDisplaySettingsExW(string device, ref Mode mode, IntPtr window, int flags, IntPtr parameter);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "ChangeDisplaySettingsExW")]
    static extern int Apply(string device, IntPtr mode, IntPtr window, int flags, IntPtr parameter);
    [DllImport("user32.dll")]
    static extern bool SetProcessDpiAwarenessContext(IntPtr context);

    const int Attached = 1, Primary = 4;
    const int Current = -1;
    const int Position = 0x20, Bits = 0x40000, Width = 0x80000, Height = 0x100000;
    const int UpdateRegistry = 1, NoReset = 0x10000000;

    /// Real pixels, whatever a monitor is scaled to.
    public static void Prepare() { SetProcessDpiAwarenessContext(new IntPtr(-4)); }

    public static List<object> All() {
        var all = new List<object>();
        var device = new Device { size = Marshal.SizeOf(typeof(Device)) };
        for (int number = 0; EnumDisplayDevicesW(null, number, ref device, 0); number++) {
            var mode = new Mode { size = (short)Marshal.SizeOf(typeof(Mode)) };
            bool attached = (device.state & Attached) != 0;
            if (attached) EnumDisplaySettingsExW(device.name, Current, ref mode, 0);
            all.Add(new {
                name = device.name,
                driver = device.description,
                attached = attached,
                main = (device.state & Primary) != 0,
                place = new[] { mode.x, mode.y, mode.width, mode.height },
            });
        }
        return all;
    }

    /// Without a width and a height, the monitor is taken off the desktop.
    public static int Place(string device, int x, int y, int width, int height) {
        var mode = new Mode {
            size = (short)Marshal.SizeOf(typeof(Mode)),
            fields = Position | Width | Height,
            x = x, y = y, width = width, height = height,
        };
        if (width > 0) { mode.fields |= Bits; mode.bitsPerPel = 32; }
        int said = ChangeDisplaySettingsExW(device, ref mode, IntPtr.Zero, UpdateRegistry | NoReset, IntPtr.Zero);
        return said != 0 ? said : Apply(null, IntPtr.Zero, IntPtr.Zero, 0, IntPtr.Zero);
    }
}
'@

[Monitors]::Prepare()
while ($null -ne ($line = [Console]::In.ReadLine())) {
    $command, $device, $numbers = $line -split ' '
    $said = 0
    if ($command -eq 'plug') {
        $x, $y, $width, $height = $numbers | ForEach-Object { [int]$_ }
        $said = [Monitors]::Place($device, $x, $y, $width, $height)
    } elseif ($command -eq 'unplug') {
        $said = [Monitors]::Place($device, 0, 0, 0, 0)
    }
    $answer = if ($said -eq 0) { @{ monitors = @([Monitors]::All()) } }
              else { @{ error = "Windows refused ($said): $line" } }
    [Console]::Out.WriteLine((ConvertTo-Json $answer -Depth 4 -Compress))
    [Console]::Out.Flush()
}

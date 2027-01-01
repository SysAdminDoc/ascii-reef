# Captures the Settings window in every theme, layout and state, and the
# scenes through reef-render, as PNGs for the README and design reviews.
#
#   powershell.exe -NoProfile -File tools\screens.ps1 -Exe target\release\AsciiReef.exe -Out screens
#
# Made for the Screens workflow's runner: it sets the display to 1920x1080,
# turns Windows contrast themes on and off, changes Text size, moves the
# mouse and deletes HKCU\Software\AsciiReef. Never run it on a desktop
# someone is using.
param(
    [string]$Exe,
    [string]$Out = 'screens',
    [string]$Render = ''
)

$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

public static class Shot
{
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct HIGHCONTRAST { public int Size; public int Flags; public string Scheme; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct DEVMODE
    {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
        public short SpecVersion, DriverVersion, Size, DriverExtra;
        public int Fields, PositionX, PositionY, DisplayOrientation, DisplayFixedOutput;
        public short Color, Duplex, YResolution, TTOption, Collate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string FormName;
        public short LogPixels;
        public int BitsPerPel, PelsWidth, PelsHeight, DisplayFlags, DisplayFrequency;
        public int ICMMethod, ICMIntent, MediaType, DitherType, Reserved1, Reserved2, PanningWidth, PanningHeight;
    }
    delegate bool EnumProc(IntPtr h, IntPtr l);

    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool SystemParametersInfoW(uint a, uint b, ref HIGHCONTRAST c, uint f);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool EnumDisplaySettingsW(string d, int n, ref DEVMODE m);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern int ChangeDisplaySettingsW(ref DEVMODE m, int f);

    public static void Aware() { SetProcessDpiAwarenessContext(new IntPtr(-4)); }

    /// 1920x1080 if the display offers it, so the widest layout fits; the
    /// size it ends up at either way.
    public static string Resolution(int w, int h)
    {
        var m = new DEVMODE(); m.Size = (short)Marshal.SizeOf(typeof(DEVMODE));
        for (int i = 0; EnumDisplaySettingsW(null, i, ref m); i++)
        {
            if (m.PelsWidth == w && m.PelsHeight == h)
            {
                m.Fields = 0x80000 | 0x100000;
                ChangeDisplaySettingsW(ref m, 0);
                break;
            }
        }
        var now = new DEVMODE(); now.Size = (short)Marshal.SizeOf(typeof(DEVMODE));
        EnumDisplaySettingsW(null, -1, ref now);
        return now.PelsWidth + "x" + now.PelsHeight;
    }

    public static bool Contrast(bool on, string scheme)
    {
        var hc = new HIGHCONTRAST();
        hc.Size = Marshal.SizeOf(typeof(HIGHCONTRAST));
        hc.Flags = on ? 1 : 0;
        hc.Scheme = scheme;
        // SPIF_UPDATEINIFILE | SPIF_SENDCHANGE
        return SystemParametersInfoW(0x43, (uint)hc.Size, ref hc, 3);
    }

    public static IntPtr Find(int pid, string cls)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) =>
        {
            uint p; GetWindowThreadProcessId(h, out p);
            var s = new StringBuilder(64); GetClassNameW(h, s, 64);
            if (p == pid && s.ToString() == cls && IsWindowVisible(h)) { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    [DllImport("user32.dll")] static extern uint GetSysColor(int i);
    public static string WindowColor() { return GetSysColor(5).ToString("x6"); }

    public static float Scale(IntPtr h) { uint d = GetDpiForWindow(h); return d == 0 ? 1f : d / 96f; }

    /// A point given in the window's device independent pixels, on screen.
    public static POINT At(IntPtr h, float x, float y)
    {
        float s = Scale(h);
        var p = new POINT { X = (int)(x * s), Y = (int)(y * s) };
        ClientToScreen(h, ref p);
        return p;
    }

    public static void Hover(IntPtr h, float x, float y) { var p = At(h, x, y); SetCursorPos(p.X, p.Y); }
    public static void Away() { SetCursorPos(0, 0); }
    public static void Front(IntPtr h) { SetForegroundWindow(h); }

    public static void Key(IntPtr h, int vk)
    {
        PostMessageW(h, 0x100, new IntPtr(vk), IntPtr.Zero);
        PostMessageW(h, 0x101, new IntPtr(vk), new IntPtr(unchecked((int)0xC0000001)));
    }

    public static void Wheel(IntPtr h, float x, float y, int notches)
    {
        var p = At(h, x, y);
        SetCursorPos(p.X, p.Y);
        long w = ((long)(notches * 120) & 0xffff) << 16;
        long l = ((long)p.Y << 16) | ((long)p.X & 0xffff);
        SendMessageW(h, 0x20A, new IntPtr(w), new IntPtr(l));
    }

    /// The client area, drawn by the window itself (Settings paints through a
    /// DC render target, which PrintWindow sees).
    public static string Save(IntPtr h, string path)
    {
        RECT wr, cr; GetWindowRect(h, out wr); GetClientRect(h, out cr);
        var origin = new POINT(); ClientToScreen(h, ref origin);
        using (var all = new Bitmap(wr.Right - wr.Left, wr.Bottom - wr.Top, PixelFormat.Format32bppArgb))
        {
            using (var g = Graphics.FromImage(all)) { IntPtr dc = g.GetHdc(); PrintWindow(h, dc, 0); g.ReleaseHdc(dc); }
            var client = new Rectangle(origin.X - wr.Left, origin.Y - wr.Top, cr.Right, cr.Bottom);
            using (var cut = all.Clone(client, PixelFormat.Format24bppRgb)) cut.Save(path, ImageFormat.Png);
        }
        return path + " " + cr.Right + "x" + cr.Bottom;
    }

    /// The client area as it shows on screen, the live scene included (it's
    /// a Direct3D child window, which PrintWindow leaves blank).
    public static string SaveScreen(IntPtr h, string path)
    {
        RECT cr; GetClientRect(h, out cr);
        var origin = new POINT(); ClientToScreen(h, ref origin);
        using (var bmp = new Bitmap(cr.Right, cr.Bottom, PixelFormat.Format24bppRgb))
        {
            using (var g = Graphics.FromImage(bmp)) g.CopyFromScreen(origin.X, origin.Y, 0, 0, new Size(cr.Right, cr.Bottom));
            bmp.Save(path, ImageFormat.Png);
        }
        return path + " " + cr.Right + "x" + cr.Bottom + " from the screen";
    }
}
'@

[Shot]::Aware()
Write-Host ('display: ' + [Shot]::Resolution(1920, 1080))

$uiaRoot = [System.Windows.Automation.AutomationElement]
$tree = [System.Windows.Automation.TreeScope]::Descendants

function Set-TextSize([int]$percent) {
    $key = 'HKCU:\Software\Microsoft\Accessibility'
    New-Item -Path $key -Force | Out-Null
    if ($percent -eq 100) {
        Remove-ItemProperty -Path $key -Name TextScaleFactor -ErrorAction SilentlyContinue
    } else {
        Set-ItemProperty -Path $key -Name TextScaleFactor -Type DWord -Value $percent
    }
}

function Open-Settings {
    Remove-Item -Path 'HKCU:\Software\AsciiReef' -Recurse -Force -ErrorAction SilentlyContinue
    $proc = Start-Process -FilePath $Exe -ArgumentList '/c' -PassThru
    $hwnd = [IntPtr]::Zero
    for ($i = 0; $i -lt 100 -and $hwnd -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $hwnd = [Shot]::Find($proc.Id, 'AsciiReefSettings')
    }
    if ($hwnd -eq [IntPtr]::Zero) { throw 'the Settings window never showed' }
    [Shot]::Away()
    [Shot]::Front($hwnd)
    # the live scene's first frames
    Start-Sleep -Milliseconds 1500
    return @{ Proc = $proc; Hwnd = $hwnd }
}

function Close-Settings($s) {
    if (-not $s.Proc.HasExited) { Stop-Process -Id $s.Proc.Id -Force }
    $s.Proc.WaitForExit(5000) | Out-Null
}

function Save-Shot($s, [string]$name) {
    Start-Sleep -Milliseconds 300
    Write-Host ([Shot]::Save($s.Hwnd, (Join-Path $Out ($name + '.png'))))
}

function Save-Screen($s, [string]$name) {
    Start-Sleep -Milliseconds 300
    Write-Host ([Shot]::SaveScreen($s.Hwnd, (Join-Path $Out ($name + '.png'))))
}

function Select-Choice($s, [string]$group, [string]$choice) {
    $win = $uiaRoot::FromHandle($s.Hwnd)
    $byName = New-Object System.Windows.Automation.PropertyCondition($uiaRoot::NameProperty, $group)
    $box = $win.FindFirst($tree, $byName)
    if ($null -eq $box) { throw ('no ' + $group + ' group') }
    $byChoice = New-Object System.Windows.Automation.PropertyCondition($uiaRoot::NameProperty, $choice)
    $item = $box.FindFirst($tree, $byChoice)
    if ($null -eq $item) { throw ('no ' + $choice + ' in ' + $group) }
    $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
    Start-Sleep -Milliseconds 400
}

# Row centers in device independent pixels (src/config.rs: ROW_TOP 66,
# ROW_H 36, the middle column from W 440; tab at 17).
function Row-Y([int]$i) { return 66 + 36 * $i + 18 }

function Capture-Theme([string]$theme) {
    # the widest layout, with the live scene
    $s = Open-Settings
    Save-Shot $s ($theme + '-wide-reef')
    # with the live scene, for the README
    Save-Screen $s ($theme + '-wide-reef-screen')
    foreach ($kind in 'Aquarium', 'Forest', 'Surface') {
        Select-Choice $s 'Options for' $kind
        Save-Shot $s ($theme + '-wide-' + $kind.ToLower())
    }
    # the Surface's column scrolled to its end
    [Shot]::Wheel($s.Hwnd, 660, 400, -30)
    [Shot]::Away()
    Save-Shot $s ($theme + '-wide-surface-end')
    Select-Choice $s 'Options for' 'Reef'
    # a row under the mouse, with its tip: the status line, OLED drift,
    # and two grayed-out rows whose tips say what turns them on
    foreach ($tip in @(@('tip', 150, 4), @('tip-drift', 150, 7), @('tip-off', 150, 2), @('tip-spread', 600, 3))) {
        [Shot]::Away()
        Start-Sleep -Milliseconds 300
        [Shot]::Hover($s.Hwnd, $tip[1], (Row-Y $tip[2]))
        Start-Sleep -Milliseconds 900
        Save-Shot $s ($theme + '-wide-hover-' + $tip[0])
    }
    # a choice under the mouse
    [Shot]::Hover($s.Hwnd, 332, (Row-Y 9))
    Start-Sleep -Milliseconds 200
    Save-Shot $s ($theme + '-wide-hover-choice')
    # a slider under the mouse
    [Shot]::Hover($s.Hwnd, 300, (Row-Y 10))
    Start-Sleep -Milliseconds 200
    Save-Shot $s ($theme + '-wide-hover-slider')
    # Done: 92 by 34, PAD from the right, 22 from the bottom of the 1308 by 606 window
    [Shot]::Hover($s.Hwnd, 1234, 567)
    Start-Sleep -Milliseconds 200
    Save-Shot $s ($theme + '-wide-hover-done')
    [Shot]::Away()
    # the mouse's leave message goes first, so it can't race the keys
    Start-Sleep -Milliseconds 500
    # keyboard focus, with the tip Tab brings up
    foreach ($n in 1..3) { [Shot]::Key($s.Hwnd, 0x09) }
    Start-Sleep -Milliseconds 900
    Save-Shot $s ($theme + '-wide-keys')
    foreach ($n in 1..8) { [Shot]::Key($s.Hwnd, 0x09) }
    Start-Sleep -Milliseconds 900
    Save-Shot $s ($theme + '-wide-keys-scene')
    Close-Settings $s
}

try {
    Capture-Theme 'dark'

    # Windows' Text size: the options alone at 150%, one scrolling column at 225%
    Set-TextSize 150
    $s = Open-Settings
    Save-Shot $s 'dark-narrow'
    Close-Settings $s
    Set-TextSize 225
    $s = Open-Settings
    Save-Shot $s 'dark-one'
    [Shot]::Wheel($s.Hwnd, 200, 400, -40)
    [Shot]::Away()
    Save-Shot $s 'dark-one-end'
    Close-Settings $s
    Set-TextSize 100

    foreach ($pair in @(@('contrast-black', 'High Contrast Black'), @('contrast-white', 'High Contrast White'))) {
        Write-Host ('contrast ' + $pair[1] + ': ' + [Shot]::Contrast($true, $pair[1]))
        Start-Sleep -Seconds 3
        Write-Host ('window color now ' + [Shot]::WindowColor())
        Capture-Theme $pair[0]
        [Shot]::Contrast($false, $pair[1]) | Out-Null
        Start-Sleep -Seconds 3
    }
} finally {
    [Shot]::Contrast($false, '') | Out-Null
    Set-TextSize 100
    Remove-Item -Path 'HKCU:\Software\AsciiReef' -Recurse -Force -ErrorAction SilentlyContinue
}

# the scenes, with the status line, in each set of colors
if ($Render -ne '') {
    $Render = (Resolve-Path $Render).Path
    foreach ($kind in 'reef', 'aquarium', 'forest', 'surface') {
        & $Render --warp --size 1920x1080 --scale 1 --times 30 --seed 7 --scene $kind --out (Join-Path $Out ('scene-' + $kind + '.png'))
        if ($LASTEXITCODE -ne 0) { throw ('reef-render failed on ' + $kind) }
    }
    foreach ($colors in 'green', 'amber', 'white') {
        & $Render --warp --size 1920x1080 --scale 1 --times 30 --seed 7 --theme $colors --out (Join-Path $Out ('scene-reef-' + $colors + '.png'))
        if ($LASTEXITCODE -ne 0) { throw ('reef-render failed on ' + $colors) }
    }
}

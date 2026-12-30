# PowerShell 7. Compile the real reader against deterministic in-memory stand-ins
# for the host and its clock. No registered widget, devices, games or network.
$ErrorActionPreference = 'Stop'
$reader = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'BatteryView.cs') -Raw -Encoding utf8
$reader = $reader -replace '(?s)\[DllImport\("kernel32.dll".*?CloseHandle\(IntPtr handle\);', ''
if ($reader.Contains('DllImport')) { throw 'Unexpected native interface in reader test' }
$stubs = @'
namespace System.Runtime.InteropServices.WindowsRuntime {}
namespace Windows.UI { public class Colors { public static int White, Transparent; } }
namespace Windows.UI.Core {
    public enum CoreDispatcherPriority { Normal }
    public class CoreWindowEventArgs {}
    public class Dispatcher {
        public System.Threading.Tasks.Task RunAsync(CoreDispatcherPriority priority, Action action) {
            action(); return System.Threading.Tasks.Task.CompletedTask;
        }
    }
}
namespace Windows.Graphics.Display {
    public class DisplayInformation {
        public static DisplayInformation Current = new DisplayInformation();
        public static DisplayInformation GetForCurrentView() => Current;
        public double RawPixelsPerViewPixel = 1;
    }
}
namespace Windows.UI.ViewManagement {
    public class ApplicationView {
        public string DisplayMonitorDeviceId = "TEST";
        public static ApplicationView GetForCurrentView() => new ApplicationView();
        public System.Collections.Generic.List<ApplicationView> GetDisplayRegions() =>
            new System.Collections.Generic.List<ApplicationView> {this};
    }
}
namespace Windows.UI.Xaml {
    public enum Visibility { Visible, Collapsed }
    public enum HorizontalAlignment { Center }
    public enum VerticalAlignment { Center }
    public class Thickness { public Thickness(params int[] values) {} }
    public class Window {
        public static Window Current;
        public Action<object, Core.CoreWindowEventArgs> Closed;
    }
    public class DispatcherTimer {
        public static DispatcherTimer Latest;
        public DispatcherTimer() { Latest = this; }
        public TimeSpan Interval;
        public Action<object, object> Tick;
        public bool Running;
        public void Start() => Running = true;
        public void Stop() => Running = false;
        public void Fire() { if (Running) Tick(null, null); }
    }
}
namespace Windows.UI.Xaml.Controls {
    public class Grid {
        public double ActualWidth = 256, ActualHeight = 128, Opacity;
        public object Background;
        public Action<object, object> Loaded;
        public Core.Dispatcher Dispatcher = new Core.Dispatcher();
        public System.Collections.Generic.List<object> Children = new System.Collections.Generic.List<object>();
    }
    public class Image : Grid { public object Source, Stretch; public double MaxWidth, MaxHeight; }
    public class TextBlock {
        public object HorizontalAlignment, VerticalAlignment, FontSize, Text, Foreground, Padding;
        public Visibility Visibility;
    }
}
namespace Windows.UI.Xaml.Media {
    public enum Stretch { Uniform }
    public class SolidColorBrush { public SolidColorBrush(int value) {} }
}
namespace Windows.UI.Xaml.Media.Imaging {
    public class WriteableBitmap {
        public int PixelWidth, PixelHeight;
        public WriteableBitmap(int w, int h) { PixelWidth = w; PixelHeight = h; }
        public WriteableBitmap PixelBuffer => this;
        public System.IO.MemoryStream AsStream() => new System.IO.MemoryStream();
        public void Invalidate() {}
    }
}
namespace Microsoft.Gaming.XboxGameBar {
    public enum XboxGameBarDisplayMode { Open, PinnedOnly }
    public class XboxGameBarWidget {
        bool visible = true;
        public Action BeforeVisible;
        public bool Visible { get { BeforeVisible?.Invoke(); return visible; } set => visible = value; }
        public bool Pinned = true, ClickThroughEnabled = true;
        public Action<XboxGameBarWidget, object> VisibleChanged;
        public XboxGameBarDisplayMode GameBarDisplayMode;
        public Action BeforeOpacity;
        public double RequestedOpacity { get { BeforeOpacity?.Invoke(); return 1; } }
    }
}
namespace BatteryHubWidget {
    public static class Host {
        public static int TickCount = 10;
        static int handles;
        static bool failMap = true;
        static IntPtr hud, strip;
        public static IntPtr CreateFileMappingFromApp(IntPtr file, IntPtr security, uint flags, ulong size, string name) {
            handles++;
            if (name == "BatteryHub.Hud.v2") return new IntPtr(1);
            if (name == "BatteryHub.Strip.v1") return new IntPtr(2);
            throw new Exception("Unexpected channel");
        }
        public static IntPtr MapViewOfFileFromApp(IntPtr handle, uint access, ulong offset, UIntPtr size) {
            if (failMap) { failMap = false; return IntPtr.Zero; }
            var data = Marshal.AllocHGlobal((int)size);
            for (int i = 0; i < 64; i += 4) Marshal.WriteInt32(data, i, 0);
            if ((int)handle == 1) hud = data; else strip = data;
            return data;
        }
        public static void UnmapViewOfFile(IntPtr data) { Marshal.FreeHGlobal(data); }
        public static void CloseHandle(IntPtr handle) { handles--; }
        static void Check(bool ok, string name) { if (!ok) throw new Exception(name); }
        static void Publish(IntPtr data, int seq, int state) {
            Marshal.WriteInt32(data, 20, 16);
            Marshal.WriteInt32(data, 24, 16);
            Marshal.WriteInt32(data, 28, state);
            Marshal.WriteInt32(data, 32, 100);
            Marshal.WriteInt32(data, 36, TickCount);
            Marshal.WriteInt32(data, 16, seq);
        }
        public static void Run() {
            TickCount = 10;
            failMap = true;
            DisplayInformation.Current.RawPixelsPerViewPixel = 1;
            var first = Window.Current = new Window();
            var batteries = new XboxGameBarWidget();
            using (var a = new BatteryView(batteries, false)) {
                var timer = DispatcherTimer.Latest;
                var image = (Image)a.Children[0];
                a.Loaded(null, null);
                Check(timer.Running && timer.Interval.TotalSeconds >= 1 && handles == 0, "failed mapping released, retry scheduled");
                timer.Fire();
                image.ActualWidth = 0;
                timer.Fire();
                Check(Marshal.ReadInt32(hud,60) == 2 && Marshal.ReadInt32(hud,44) == 0, "idle widget still reports click-through");
                batteries.ClickThroughEnabled = false;
                batteries.GameBarDisplayMode = XboxGameBarDisplayMode.PinnedOnly;
                timer.Fire();
                Check(Marshal.ReadInt32(hud,60) == 4, "pin immediately refreshes click-through without an image");
                image.ActualWidth = 256;
                batteries.GameBarDisplayMode = XboxGameBarDisplayMode.Open;
                batteries.ClickThroughEnabled = true;
                timer.Fire();
                Check(Marshal.ReadInt32(hud,60) == 2, "empty image has no frame bit even with a layout size");
                Check(handles == 1 && timer.Interval.TotalMilliseconds == 150, "retry opens channel");
                Window.Current = new Window();
                using (var b = new BatteryView(new XboxGameBarWidget(), true)) {
                    var other = DispatcherTimer.Latest;
                    b.Loaded(null, null);
                    Check(handles == 2 && strip != hud, "distinct widget mappings");
                    batteries.BeforeOpacity = () => { TickCount++; Publish(hud, 2, 1); };
                    timer.Fire();
                    batteries.BeforeOpacity = null;
                    Check(image.Source != null && Marshal.ReadInt32(hud, 44) == 2, "producer advanced during SDK calls");
                    DisplayInformation.Current.RawPixelsPerViewPixel = 2;
                    timer.Fire();
                    Check(Marshal.ReadInt32(hud, 12) == 192 && image.MaxWidth == 8, "live DPI change");
                    DisplayInformation.Current.RawPixelsPerViewPixel = double.NaN;
                    timer.Fire();
                    Check(Marshal.ReadInt32(hud, 12) == 192 && image.MaxWidth == 8, "invalid scale retains last valid DPI");
                    DisplayInformation.Current.RawPixelsPerViewPixel = 2;
                    TickCount += 3001;
                    timer.Fire();
                    Check(image.Source == null && Marshal.ReadInt32(hud, 44) == 0, "stale frame cleared");
                    TickCount -= 3001; // same low 32 bits one clock cycle later
                    timer.Fire();
                    Check(image.Source == null, "expired heartbeat cannot revive");
                    TickCount++;
                    Publish(hud, 2, 1);
                    timer.Fire();
                    Check(image.Source != null, "heartbeat-only recovery");
                    TickCount = -5;
                    Publish(hud, 4, 3);
                    TickCount = 2;
                    timer.Fire();
                    Check(Marshal.ReadInt32(hud, 44) == 4, "fresh guide across wrap");
                    batteries.GameBarDisplayMode = XboxGameBarDisplayMode.PinnedOnly;
                    Marshal.WriteInt32(hud, 16, 5);
                    timer.Fire();
                    Check(image.Source == null && ((TextBlock)a.Children[1]).Visibility == Visibility.Collapsed, "no guide while writer stalled");
                    Publish(hud, 6, 3);
                    timer.Fire();
                    Check(image.Source == null, "no pinned preview");
                    batteries.Visible = false;
                    batteries.VisibleChanged(batteries, null);
                    Check(handles == 1 && !timer.Running && other.Running, "hidden reader released independently");
                    batteries.Visible = true;
                    batteries.VisibleChanged(batteries, null);
                    Check(handles == 2 && timer.Running, "reader reattached");
                    batteries.BeforeOpacity = () => { throw new COMException("temporary"); };
                    timer.Fire();
                    Check(handles == 1 && timer.Running && timer.Interval.TotalSeconds >= 1 && other.Running,
                        "temporary SDK failure releases only this channel");
                    batteries.BeforeOpacity = null;
                    timer.Fire();
                    Check(handles == 2 && timer.Interval.TotalMilliseconds == 150, "SDK recovery reopens channel");
                    batteries.Visible = false;
                    timer.Fire();
                    Check(handles == 1 && !timer.Running, "missed visibility event detected");
                    batteries.Visible = true;
                    batteries.VisibleChanged(batteries, null);
                    Check(handles == 2 && timer.Running, "show after missed event");
                    batteries.BeforeOpacity = () => first.Closed(null, null);
                    timer.Fire();
                    Publish(strip, 8, 1);
                    other.Fire();
                    Check(handles == 1 && first.Closed == null && timer.Tick == null && batteries.VisibleChanged == null,
                        "closing one window releases subscriptions");
                    Check(Marshal.ReadInt32(strip, 44) == 8, "strip survives closing HUD");
                }
            }
            Check(handles == 0, "all mapping handles released");
            var third = Window.Current = new Window();
            var ending = new XboxGameBarWidget();
            using (var c = new BatteryView(ending, true)) {
                ending.BeforeVisible = () => third.Closed(null, null);
                c.Loaded(null, null);
                Check(handles == 0 && !DispatcherTimer.Latest.Running, "close during visibility check cannot reattach");
            }
        }
    }
}
'@
Add-Type -TypeDefinition ("using static BatteryHubWidget.Host;`nusing Environment = BatteryHubWidget.Host;`n" + $reader + $stubs)
[BatteryHubWidget.Host]::Run()
Write-Host 'Widget reader passed: mapping retry, clocks, DPI, pin transitions, independent windows and cleanup.'

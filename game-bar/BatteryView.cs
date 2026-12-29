using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Threading;
using Microsoft.Gaming.XboxGameBar;
using Windows.Graphics.Display;
using Windows.UI;
using Windows.UI.Xaml;
using Windows.UI.Xaml.Controls;
using Windows.UI.Xaml.Media;
using Windows.UI.Xaml.Media.Imaging;

namespace BatteryHubWidget
{
    // This widget owns the section, not a file. Only premultiplied BGRA pixels
    // are received. The widget never opens device handles or a network socket.
    sealed class BatteryView : Grid, IDisposable
    {
        readonly string channel;
        const int Capacity = 64 + 1536 * 768 * 4;
        const int Magic = 0x42485732;

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        static extern IntPtr CreateFileMappingFromApp(IntPtr file, IntPtr security, uint protection, ulong size, string name);
        [DllImport("kernel32.dll")]
        static extern IntPtr MapViewOfFileFromApp(IntPtr handle, uint access, ulong offset, UIntPtr bytes);
        [DllImport("kernel32.dll")] static extern bool UnmapViewOfFile(IntPtr address);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

        readonly XboxGameBarWidget widget;
        readonly Image image = new Image { Stretch = Stretch.Uniform };
        readonly TextBlock hint = new TextBlock {
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            FontSize = 16, Text = "⠿   BatteryHub   —",
            Foreground = new SolidColorBrush(Colors.White),
        };
        readonly Window window = Window.Current;
        readonly DispatcherTimer timer = new DispatcherTimer();
        IntPtr section, data;
        int last, displayTick;
        int? expiredHeartbeat;
        bool positioning;
        int clickThrough;
        bool lastPinnedOnly, updating;
        void ReadClickThrough()
        {
            // Game Bar owns hit testing of the host window. This SDK
            // property is read-only and applies to all pinned widgets.
            try { clickThrough = widget.ClickThroughEnabled ? 2 : 4; }
            catch (Exception) { clickThrough = 0; }
        }
        double lastScale;
        volatile bool disposed;
        WriteableBitmap bitmap;
        byte[] pixels;

        public BatteryView(XboxGameBarWidget owner, bool strip)
        {
            widget = owner;
            channel = strip ? "BatteryHub.Strip.v1" : "BatteryHub.Hud.v2";
            if (strip) hint.Text = "⠿   BatteryHub Strip";
            Background = new SolidColorBrush(Colors.Transparent);
            hint.Padding = new Thickness(14, 7, 14, 7);
            Children.Add(image);
            Children.Add(hint);
            window.Closed += Closed;
            timer.Tick += Tick;
            widget.VisibleChanged += VisibilityChanged;
            Loaded += (s, e) => Sync();
        }

        void Closed(object sender, Windows.UI.Core.CoreWindowEventArgs args) => Dispose();

        async void VisibilityChanged(XboxGameBarWidget sender, object args)
        {
            if (disposed) return;
            try { await Dispatcher.RunAsync(Windows.UI.Core.CoreDispatcherPriority.Normal, Sync); }
            catch (Exception) when (disposed) { }
        }

        void Tick(object sender, object args) => Sync();

        void Sync()
        {
            if (disposed || updating) return;
            updating = true;
            try
            {
                bool visible = widget.Visible;
                // A host property call can synchronously close this view.
                if (disposed) return;
                if (!visible)
                {
                    Stop();
                    return;
                }
                if (data == IntPtr.Zero) Attach();
                else Read();
            }
            catch (Exception ex) when (ex is COMException || ex is InvalidOperationException)
            {
                // The host can retire or recreate an SDK view during a mode
                // switch. Never leave the last frame visible after a failure.
                Retry();
            }
            finally { updating = false; }
        }

        void Retry()
        {
            Stop();
            if (disposed) return;
            timer.Interval = TimeSpan.FromSeconds(2);
            timer.Start();
        }

        void Attach()
        {
            timer.Stop();
            section = CreateFileMappingFromApp(new IntPtr(-1), IntPtr.Zero, 4, Capacity, channel);
            if (section != IntPtr.Zero)
                data = MapViewOfFileFromApp(section, 6, 0, new UIntPtr(Capacity));
            if (data == IntPtr.Zero)
            {
                // A transient mapping failure must not require unpinning or
                // relaunching the widget. Retry only while the host is visible.
                Retry();
                return;
            }
            Marshal.WriteInt32(data, 44, 0);
            Marshal.WriteInt32(data, 0, Magic);
            displayTick = unchecked(Environment.TickCount - 2000);
            timer.Interval = TimeSpan.FromMilliseconds(150);
            timer.Start();
            Read();
        }

        internal static double NormalizeOpacity(double value)
        {
            if (double.IsNaN(value) || double.IsInfinity(value)) return 1;
            return Math.Max(0, Math.Min(1, value > 1 ? value / 100 : value));
        }

        // Match EnumDisplayDevices' monitor interface without exporting the path.
        // Older shells and cloned displays may not provide a single monitor.
        static int MonitorKey()
        {
            try
            {
                var regions = Windows.UI.ViewManagement.ApplicationView.GetForCurrentView().GetDisplayRegions();
                if (regions.Count != 1) return 0;
                string id = regions[0].DisplayMonitorDeviceId;
                if (string.IsNullOrEmpty(id)) return 0;
                uint key = 2166136261;
                foreach (char ch in id.ToUpperInvariant())
                    key = unchecked((key ^ ch) * 16777619);
                return unchecked((int)key);
            }
            catch (Exception) { return 0; }
        }

        void Clear(bool hidden)
        {
            if (data != IntPtr.Zero && last != 0)
            {
                Marshal.WriteInt32(data, 60, clickThrough);
                Marshal.WriteInt32(data, 44, 0);
            }
            if (last == 0 && pixels == null && hint.Visibility == (hidden ? Visibility.Collapsed : Visibility.Visible)) return;
            image.Source = null;
            bitmap = null;
            pixels = null;
            last = 0;
            positioning = false;
            hint.Visibility = hidden ? Visibility.Collapsed : Visibility.Visible;
        }

        void Read()
        {
            var scale = DisplayInformation.GetForCurrentView().RawPixelsPerViewPixel;
            if (!(scale >= 1) || double.IsInfinity(scale)) scale = Math.Max(lastScale, 1);
            var pinnedOnly = widget.GameBarDisplayMode == XboxGameBarDisplayMode.PinnedOnly;
            bool pinned = widget.Pinned;
            // The installed Game Bar reports 1.0 when fully opaque. Some SDK
            // versions describe percentages instead. Never divide twice.
            var requestedOpacity = widget.RequestedOpacity;
            double opacity = pinnedOnly ? NormalizeOpacity(requestedOpacity) : 1;
            int now = Environment.TickCount;
            bool refreshMonitor = scale != lastScale || unchecked((uint)(now - displayTick)) >= 1500;
            if (refreshMonitor || pinnedOnly != lastPinnedOnly)
            {
                ReadClickThrough();
                lastPinnedOnly = pinnedOnly;
            }
            int monitor = refreshMonitor ? MonitorKey() : 0;
            if (disposed || data == IntPtr.Zero) return;
            if (refreshMonitor)
            {
                Marshal.WriteInt32(data, 56, monitor);
                displayTick = now;
                if (scale != lastScale && bitmap != null) SetBudget(scale);
                lastScale = scale;
            }
            if (Opacity != opacity) Opacity = opacity;
            int viewWidth = (int)Math.Max(96, Math.Min(1536, ActualWidth * scale));
            int viewHeight = (int)Math.Max(48, Math.Min(768, ActualHeight * scale));
            // Input settings are meaningful while a strip is idle. Reserve
            // bit zero for the independent image acknowledgement.
            bool laidOut = last != 0 && image.ActualWidth > 0 && image.ActualHeight > 0;
            if (disposed) return;
            Marshal.WriteInt32(data, 4, viewWidth);
            Marshal.WriteInt32(data, 8, viewHeight);
            Marshal.WriteInt32(data, 12, (int)Math.Round(96 * scale));
            Marshal.WriteInt32(data, 48, (int)Math.Round(opacity * 100));
            Marshal.WriteInt32(data, 52, (pinnedOnly ? 1 : 0) | (pinned ? 2 : 0));
            Marshal.WriteInt32(data, 60, (laidOut ? 1 : 0) | clickThrough);
            Thread.MemoryBarrier();
            Marshal.WriteInt32(data, 40, Environment.TickCount);
            int seq = Marshal.ReadInt32(data, 16);
            Thread.MemoryBarrier();
            int tick = Marshal.ReadInt32(data, 36);
            // Sample the clock *after* the producer heartbeat. It may have
            // advanced during the display/SDK calls above. An expired frame
            // cannot become fresh again when the 32-bit system clock wraps.
            if (seq == 0 || expiredHeartbeat == tick || unchecked((uint)(Environment.TickCount - tick)) > 3000)
            {
                if (seq != 0) expiredHeartbeat = tick;
                Clear(pinnedOnly);
                return;
            }
            expiredHeartbeat = null;
            // Even an interrupted writer (odd sequence) must not leave a
            // positioning guide or a placeholder visible in a pinned game.
            if (pinnedOnly && (positioning || last == 0)) Clear(true);
            if (disposed || (seq & 1) != 0) return;
            if (seq == last) return;
            int width = Marshal.ReadInt32(data, 20), height = Marshal.ReadInt32(data, 24);
            int state = Marshal.ReadInt32(data, 28);
            if ((state != 1 && (state != 3 || pinnedOnly)) || width < 1 || width > 1536 || height < 1 || height > 768)
            {
                Thread.MemoryBarrier();
                if (seq == Marshal.ReadInt32(data, 16)) Clear(pinnedOnly);
                return;
            }
            int size = width * height * 4;
            if (pixels == null || pixels.Length != size) pixels = new byte[size];
            Marshal.Copy(IntPtr.Add(data, 64), pixels, 0, size);
            int alpha = Marshal.ReadInt32(data, 32);
            Thread.MemoryBarrier();
            if (seq != Marshal.ReadInt32(data, 16)) return;
            if (bitmap == null || bitmap.PixelWidth != width || bitmap.PixelHeight != height)
                bitmap = new WriteableBitmap(width, height);
            using (var stream = bitmap.PixelBuffer.AsStream()) stream.Write(pixels, 0, size);
            SetBudget(scale);
            image.Source = bitmap;
            bitmap.Invalidate();
            image.Opacity = Math.Max(0, Math.Min(1, alpha / 100.0));
            hint.Visibility = Visibility.Collapsed;
            if (disposed) return;
            positioning = state == 3;
            last = seq;
            Marshal.WriteInt32(data, 44, seq);
        }

        void SetBudget(double scale)
        {
            // Avoid stretching a native pixel image to fill a large host window.
            image.MaxWidth = bitmap.PixelWidth / Math.Max(1, scale);
            image.MaxHeight = bitmap.PixelHeight / Math.Max(1, scale);
        }

        void Stop()
        {
            timer.Stop();
            try { Clear(true); }
            finally
            {
                expiredHeartbeat = null;
                if (data != IntPtr.Zero) UnmapViewOfFile(data);
                if (section != IntPtr.Zero) CloseHandle(section);
                data = section = IntPtr.Zero;
            }
        }

        public void Dispose()
        {
            if (disposed) return;
            disposed = true;
            window.Closed -= Closed;
            timer.Tick -= Tick;
            widget.VisibleChanged -= VisibilityChanged;
            Stop();
        }
    }
}

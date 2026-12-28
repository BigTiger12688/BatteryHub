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
        const string Channel = "BatteryHub.Hud.v1";
        const int Capacity = 64 + 1536 * 768 * 4;
        const int Magic = 0x42485731;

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
            FontSize = 16, Text = "BatteryHub  ·  —",
            Foreground = new SolidColorBrush(Colors.White),
        };
        readonly DispatcherTimer timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(350) };
        IntPtr section, data;
        int last;
        bool disposed;
        WriteableBitmap bitmap;
        byte[] pixels;

        public BatteryView(XboxGameBarWidget owner)
        {
            widget = owner;
            Background = new SolidColorBrush(Colors.Transparent);
            Children.Add(image);
            Children.Add(hint);
            timer.Tick += Read;
            widget.VisibleChanged += VisibilityChanged;
            Loaded += (s, e) => Sync();
        }

        async void VisibilityChanged(XboxGameBarWidget sender, object args)
        {
            if (disposed) return;
            try { await Dispatcher.RunAsync(Windows.UI.Core.CoreDispatcherPriority.Normal, Sync); }
            catch (Exception) when (disposed) { }
        }

        void Sync()
        {
            if (disposed) return;
            if (!widget.Visible) { Stop(); return; }
            if (data != IntPtr.Zero) return;
            section = CreateFileMappingFromApp(new IntPtr(-1), IntPtr.Zero, 4, Capacity, Channel);
            if (section != IntPtr.Zero)
                data = MapViewOfFileFromApp(section, 6, 0, new UIntPtr(Capacity));
            if (data == IntPtr.Zero) { Stop(); return; }
            Marshal.WriteInt32(data, 0, Magic);
            timer.Start();
            Read(null, null);
        }

        internal static double NormalizeOpacity(double value)
        {
            if (double.IsNaN(value) || double.IsInfinity(value)) return 1;
            return Math.Max(0, Math.Min(1, value > 1 ? value / 100 : value));
        }

        void Clear(bool hidden)
        {
            image.Source = null;
            bitmap = null;
            pixels = null;
            last = 0;
            hint.Visibility = hidden ? Visibility.Collapsed : Visibility.Visible;
        }

        void Read(object sender, object args)
        {
            if (data == IntPtr.Zero) return;
            var scale = DisplayInformation.GetForCurrentView().RawPixelsPerViewPixel;
            Marshal.WriteInt32(data, 4, (int)Math.Max(96, Math.Min(1536, ActualWidth * scale)));
            Marshal.WriteInt32(data, 8, (int)Math.Max(48, Math.Min(768, ActualHeight * scale)));
            Marshal.WriteInt32(data, 12, (int)Math.Round(96 * scale));
            Marshal.WriteInt32(data, 40, Environment.TickCount);
            var pinnedOnly = widget.GameBarDisplayMode == XboxGameBarDisplayMode.PinnedOnly;
            var opacity = widget.RequestedOpacity;
            // The installed Game Bar reports 1.0 when fully opaque. Some SDK
            // documentation describes percentages instead. Never divide twice.
            Opacity = pinnedOnly ? NormalizeOpacity(opacity) : 1;
            Marshal.WriteInt32(data, 48, (int)Math.Round(Opacity * 100));
            Marshal.WriteInt32(data, 52, (pinnedOnly ? 1 : 0) | (widget.Pinned ? 2 : 0));
            Marshal.WriteInt32(data, 56, (int)image.ActualWidth);
            Marshal.WriteInt32(data, 60, (int)image.ActualHeight);
            int seq = Marshal.ReadInt32(data, 16);
            Thread.MemoryBarrier();
            int tick = Marshal.ReadInt32(data, 36);
            if (tick == 0 || unchecked((uint)(Environment.TickCount - tick)) > 4500)
            {
                Clear(pinnedOnly);
                return;
            }
            if ((seq & 1) != 0 || seq == last) return;
            int width = Marshal.ReadInt32(data, 20), height = Marshal.ReadInt32(data, 24);
            int state = Marshal.ReadInt32(data, 28);
            if (state != 1 || width < 1 || width > 1536 || height < 1 || height > 768)
            {
                Clear(state == 2);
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
            image.Source = bitmap;
            bitmap.Invalidate();
            image.Opacity = Math.Max(0, Math.Min(1, alpha / 100.0));
            hint.Visibility = Visibility.Collapsed;
            last = seq;
            Marshal.WriteInt32(data, 44, seq);
        }

        void Stop()
        {
            timer.Stop();
            if (data != IntPtr.Zero) UnmapViewOfFile(data);
            if (section != IntPtr.Zero) CloseHandle(section);
            data = section = IntPtr.Zero;
            Clear(false);
        }

        public void Dispose()
        {
            disposed = true;
            widget.VisibleChanged -= VisibilityChanged;
            Stop();
        }
    }
}

using System;
using Microsoft.Gaming.XboxGameBar;
using Windows.ApplicationModel.Activation;
using Windows.UI.Xaml;
using Windows.UI.Xaml.Controls;

namespace BatteryHubWidget
{
    sealed partial class App : Application
    {
        public App() { InitializeComponent(); }

        protected override void OnActivated(IActivatedEventArgs args)
        {
            if (!(args is XboxGameBarWidgetActivatedEventArgs launch) || !launch.IsLaunchActivation)
                return;

            var window = Window.Current;
            // A fresh launch can reuse this window. Retire only its old reader,
            // never the other widget hosted in a separate window.
            if (window.Content is Frame old && old.Content is Page page && page.Content is BatteryView previous)
                previous.Dispose();
            var frame = new Frame();
            window.Content = frame;
            var widget = new XboxGameBarWidget(launch, window.CoreWindow, frame);
            var view = new BatteryView(widget, widget.AppExtensionId == "Strip");
            frame.Content = new Page { Content = view };
            window.Activate();
        }

        // Only OnActivated owns the actual Game Bar view. Store "Open" and
        // ordinary shell launches must not create a second desktop window.
        protected override async void OnLaunched(LaunchActivatedEventArgs args)
        {
            if (args.PrelaunchActivated || Window.Current.Content != null) return;
            var window = Window.Current;
            var view = Windows.UI.ViewManagement.ApplicationView.GetForCurrentView();
            try
            {
                string family = Windows.ApplicationModel.Package.Current.Id.FamilyName;
                var uri = new System.Uri("ms-gamebar://launch/activate/" + family + "_Widget_Batteries");
                await Windows.System.Launcher.LaunchUriAsync(uri);
            }
            catch (System.Exception) { /* Game Bar may be disabled or missing. */ }
            // Activation can arrive while LaunchUriAsync is in flight. Never
            // close a view that Game Bar now owns or exit the widget process.
            if (window.Content != null) return;
            try { await view.TryConsolidateAsync(); }
            catch (System.Exception) { /* The shell already consolidated this view. */ }
        }
    }
}

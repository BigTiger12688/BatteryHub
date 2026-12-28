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
            var frame = new Frame();
            window.Content = frame;
            var widget = new XboxGameBarWidget(launch, window.CoreWindow, frame);
            var view = new BatteryView(widget);
            frame.Content = new Page { Content = view };
            window.Closed += (s, e) => view.Dispose();
            window.Activate();
        }

        protected override void OnLaunched(LaunchActivatedEventArgs args)
        {
            if (args.PrelaunchActivated) return;
            var window = Window.Current;
            if (window.Content == null)
                window.Content = new TextBlock {
                    Text = "Win + G   →   BatteryHub   →   📌",
                    FontSize = 20,
                    HorizontalAlignment = HorizontalAlignment.Center,
                    VerticalAlignment = VerticalAlignment.Center
                };
            window.Activate();
        }
    }
}

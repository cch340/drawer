namespace Loupedeck.CropmarkPlugin
{
    using System;
    using System.Diagnostics;

    // Each action opens a cropmark:// link. The Cropmark app (which registers that link
    // scheme) does the actual capture, exactly as if its keyboard shortcut was pressed.
    public abstract class CropmarkCommand : PluginDynamicCommand
    {
        private readonly String _link;

        protected CropmarkCommand(String displayName, String description, String link)
            : base(displayName: displayName, description: description, groupName: "Cropmark")
        {
            this._link = link;
        }

        protected override void RunCommand(String actionParameter)
        {
            try
            {
                using var open = Process.Start(new ProcessStartInfo("/usr/bin/open", this._link) { UseShellExecute = false });
                PluginLog.Info($"Opened {this._link}");
            }
            catch (Exception ex)
            {
                PluginLog.Error(ex, $"Couldn't open {this._link}. Is Cropmark installed?");
            }
        }
    }

    public class CaptureAreaCommand : CropmarkCommand
    {
        public CaptureAreaCommand()
            : base("Capture Area", "Drag to select part of the screen, then mark it up", "cropmark://area") { }
    }

    public class CaptureFullScreenCommand : CropmarkCommand
    {
        public CaptureFullScreenCommand()
            : base("Capture Full Screen", "Capture the screen under the pointer", "cropmark://fullscreen") { }
    }

    public class CopyTextCommand : CropmarkCommand
    {
        public CopyTextCommand()
            : base("Copy Text from Area", "Select an area and copy the text or QR code in it", "cropmark://text") { }
    }

    public class ScrollingCaptureCommand : CropmarkCommand
    {
        public ScrollingCaptureCommand()
            : base("Scrolling Capture", "Select an area, then scroll to capture a long page", "cropmark://scrolling") { }
    }

    public class CaptureFullPageCommand : CropmarkCommand
    {
        public CaptureFullPageCommand()
            : base("Capture Full Page", "Select an area, then Cropmark scrolls it and captures the whole page", "cropmark://fullpage") { }
    }

    public class CaptureLastAreaCommand : CropmarkCommand
    {
        public CaptureLastAreaCommand()
            : base("Capture Last Area", "Capture the same area as last time", "cropmark://lastarea") { }
    }
}

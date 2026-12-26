using System.Windows.Automation;

// No UIA Invoke/SetFocus or application hooks: UIA observes, Windows delivers input.
sealed class Window(Process process, Library library)
{
    [DllImport("user32")] static extern nint GetForegroundWindow();
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(nint window, out uint pid);
    [DllImport("user32")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32")] static extern uint SendInput(uint count, Input[] events, int size);
    [DllImport("user32")] static extern bool SetProcessDpiAwarenessContext(nint value);
    [DllImport("user32")] static extern int GetSystemMetrics(int index);

    [StructLayout(LayoutKind.Explicit, Size = 40)] // x64 INPUT / KEYBDINPUT
    struct Input
    {
        [FieldOffset(0)] public uint Type;
        [FieldOffset(8)] public ushort Key;
        [FieldOffset(12)] public uint Flags;
    }

    internal static void RequireDesktop()
    {
        if (RuntimeInformation.ProcessArchitecture != Architecture.X64 || !Environment.UserInteractive ||
            Console.IsInputRedirected || GetSystemMetrics(0x1000) != 0 || GetForegroundWindow() == 0 ||
            !SetProcessDpiAwarenessContext(-4)) throw new InvalidOperationException();
    }

    nint handle;

    internal void Await(string? focus, bool refreshed = false)
    {
        long start = Stopwatch.GetTimestamp();
        do
        {
            process.Refresh();
            if (process.HasExited) throw new InvalidOperationException();
            if (handle == 0) handle = process.MainWindowHandle;
            if (handle != 0 && GetForegroundWindow() == handle && process.MainWindowTitle == "PromptHub")
            {
                try
                {
                    if (Read()?.Matches(library, focus, refreshed) == true) return;
                }
                catch (ElementNotAvailableException) { /* AccessKit replaced the tree mid-read. */ }
            }
            Thread.Sleep(75);
        } while (Stopwatch.GetElapsedTime(start) < TimeSpan.FromSeconds(15));
        throw new TimeoutException();
    }

    Observation? Read()
    {
        var root = AutomationElement.FromHandle(handle);
        if (root.Current.ProcessId != process.Id || root.Current.Name != "PromptHub" || root.Current.IsOffscreen)
            return null;
        var bounds = root.Current.BoundingRectangle;
        var request = new CacheRequest();
        request.Add(AutomationElement.NameProperty);
        request.Add(AutomationElement.ControlTypeProperty);
        request.Add(AutomationElement.IsOffscreenProperty);
        request.Add(AutomationElement.BoundingRectangleProperty);
        request.Add(AutomationElement.IsEnabledProperty);
        request.Add(AutomationElement.HasKeyboardFocusProperty);
        using var cache = request.Activate();
        var nodes = root.FindAll(TreeScope.Descendants, new OrCondition(
                new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button),
                new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.ListItem),
                new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Text)))
            .Cast<AutomationElement>().Select(e => e.Cached)
            .Where(e => !e.IsOffscreen && e.BoundingRectangle is { Width: > 0, Height: > 0 } rect &&
                bounds.Contains(new System.Windows.Point(rect.Left + rect.Width / 2, rect.Top + rect.Height / 2)))
            .ToArray();
        var buttons = nodes.Where(e => e.ControlType == ControlType.Button && e.IsEnabled).ToArray();
        bool Enabled(string name) => buttons.Count(e => e.Name == name) == 1;
        var text = nodes.Where(e => e.ControlType == ControlType.Text || e.ControlType == ControlType.ListItem)
            .OrderBy(e => e.BoundingRectangle.Top).ThenBy(e => e.BoundingRectangle.Left).Select(e => e.Name).ToArray();
        return new(text, Enabled(Observation.QuitName), Enabled(Observation.RefreshName),
            buttons.Where(e => e.HasKeyboardFocus).Select(e => e.Name).SingleOrDefault());
    }

    internal void Tab() => Press(9);
    internal void Space() => Press(32);

    void Press(ushort key)
    {
        // Never move focus back from a different foreground app or replay partial input.
        if (process.HasExited || handle == 0 || GetWindowThreadProcessId(handle, out uint pid) == 0 ||
            pid != process.Id || GetAsyncKeyState(16) < 0 || GetAsyncKeyState(17) < 0 || GetAsyncKeyState(18) < 0 ||
            GetAsyncKeyState(91) < 0 || GetAsyncKeyState(92) < 0 || GetForegroundWindow() != handle ||
            SendInput(2, [new() { Type = 1, Key = key }, new() { Type = 1, Key = key, Flags = 2 }], 40) != 2)
            throw new InvalidOperationException();
    }
}

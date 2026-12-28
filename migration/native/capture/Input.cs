using System.Windows.Automation;

sealed class Input(nint window, int processId, uint dpi = 96)
{
    [StructLayout(LayoutKind.Explicit, Size = 40)]
    struct Event
    {
        [FieldOffset(0)] public uint Type;
        [FieldOffset(8)] public ushort Key;
        [FieldOffset(12)] public uint KeyFlags;
        [FieldOffset(16)] public int Wheel;
        [FieldOffset(20)] public uint MouseFlags;
        [FieldOffset(24)] public long KeyTag;
        [FieldOffset(32)] public long MouseTag;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Rectangle { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    struct PointXY { public int X, Y; }

    [DllImport("user32")] static extern bool GetWindowRect(nint hwnd, out Rectangle rect);
    [DllImport("user32")] static extern bool GetClientRect(nint hwnd, out Rectangle rect);
    [DllImport("user32")] static extern bool ClientToScreen(nint hwnd, ref PointXY origin);
    [DllImport("user32")] static extern bool SetWindowPos(nint hwnd, nint after, int x, int y, int w, int h, uint flags);
    [DllImport("user32")] static extern nint GetForegroundWindow();
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(nint hwnd, out uint pid);
    [DllImport("user32")] static extern nint GetKeyboardLayout(uint thread);
    [DllImport("user32")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32")] static extern nint WindowFromPoint(PointXY point);
    [DllImport("user32")] static extern nint GetAncestor(nint hwnd, uint flags);
    [DllImport("user32")] static extern uint SendInput(uint count, Event[] input, int size);
    [DllImport("user32")] static extern uint GetDpiForWindow(nint hwnd);
    [DllImport("user32")] static extern nint GetDC(nint hwnd);
    [DllImport("user32")] static extern int ReleaseDC(nint hwnd, nint dc);
    [DllImport("gdi32")] static extern int GetDeviceCaps(nint dc, int attr);
    [DllImport("user32")] static extern int GetSystemMetrics(int index);
    [DllImport("user32")] static extern bool SetProcessDpiAwarenessContext(nint awareness);
    [DllImport("user32")] static extern nint SetThreadDpiAwarenessContext(nint awareness);
    [DllImport("user32")] static extern nint GetThreadDpiAwarenessContext();
    [DllImport("user32")] static extern bool AreDpiAwarenessContextsEqual(nint a, nint b);
    [DllImport("kernel32")] static extern bool GetPhysicallyInstalledSystemMemory(out ulong kb);

    internal static bool DpiReady(bool local, Func<bool> setProcess, Func<bool> setThread, Func<bool> verified)
    {
        if (!local) return setProcess();
        // The desktop runtime can set the process default before Main. The
        // local replay is synchronous on this thread until the recorder exits.
        return (setProcess() || setThread()) && verified();
    }

    internal static (int width, int height, int refresh, ulong memory) Display(bool localDiagnostic = false)
    {
        const int perMonitorV2 = -4;
        if (!DpiReady(localDiagnostic,
                () => SetProcessDpiAwarenessContext(perMonitorV2),
                () => SetThreadDpiAwarenessContext(perMonitorV2) != 0,
                () => AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), perMonitorV2)) ||
            !Environment.UserInteractive ||
            (!localDiagnostic && GetSystemMetrics(80) != 1) || GetSystemMetrics(0x1000) != 0 ||
            !GetPhysicallyInstalledSystemMemory(out ulong kb)) throw new InvalidDataException();
        nint dc = GetDC(0);
        int refresh = GetDeviceCaps(dc, 116); // VREFRESH
        ReleaseDC(0, dc);
        int width = GetSystemMetrics(0), height = GetSystemMetrics(1);
        if (width < 1280 || height < 900 || refresh <= 0 || (!localDiagnostic && refresh != 60))
            throw new InvalidDataException();
        return (width, height, refresh, kb / 1024);
    }

    internal static uint WindowDpi(nint hwnd) => GetDpiForWindow(hwnd);

    internal uint Dpi => dpi;
    internal bool Active => GetForegroundWindow() == window;

    internal void Foreground()
    {
        if (window == 0 || GetForegroundWindow() != window || dpi == 0 || GetDpiForWindow(window) != dpi ||
            GetWindowThreadProcessId(window, out uint actual) == 0 || actual != processId)
            throw new InvalidDataException();
    }

    [StructLayout(LayoutKind.Sequential)]
    struct LastInput { public uint Size, Stamp; }
    [StructLayout(LayoutKind.Sequential, Size = 48)]
    struct Message { }
    delegate void ForegroundChange(nint hook, uint type, nint hwnd, int obj, int child, uint thread, uint time);
    [DllImport("user32")] static extern bool GetLastInputInfo(ref LastInput input);
    [DllImport("user32")] static extern nint SetWinEventHook(uint min, uint max, nint module,
        ForegroundChange callback, uint process, uint thread, uint flags);
    [DllImport("user32")] static extern bool UnhookWinEvent(nint hook);
    [DllImport("user32")] static extern bool PeekMessageW(out Message message, nint hwnd, uint min, uint max, uint remove);

    // Local operator handoff only. Wait for an uninterrupted foreground
    // interval before moving the pointer; never resume an interrupted trial.
    internal void Arm(long deadline, uint quietMs)
    {
        LastInput last = new() { Size = 8 };
        uint start = unchecked((uint)Environment.TickCount);
        while (Stopwatch.GetTimestamp() < deadline)
        {
            if (!GetLastInputInfo(ref last)) throw new InvalidDataException();
            uint now = unchecked((uint)Environment.TickCount);
            if (!Active) start = now;
            else if (now - start >= quietMs && now - last.Stamp >= quietMs) return;
            Thread.Sleep(10);
        }
        throw new TimeoutException();
    }

    internal (long start, long end) Idle()
    {
        bool interrupted = false;
        ForegroundChange changed = (_, _, hwnd, _, _, _, _) => interrupted |= hwnd != window;
        // Out-of-context EVENT_SYSTEM_FOREGROUND is delivered on this thread.
        nint hook = SetWinEventHook(3, 3, 0, changed, 0, 0, 0);
        if (hook == 0) throw new InvalidDataException();
        try
        {
            LastInput last = new() { Size = 8 };
            if (!GetLastInputInfo(ref last)) throw new InvalidDataException();
            uint previous = last.Stamp;
            var client = Client();
            long start = Stopwatch.GetTimestamp(), end;
            do
            {
                Thread.Sleep(10);
                while (PeekMessageW(out _, 0, 0, 0, 1)) { }
                if (interrupted || Client() != client || !GetLastInputInfo(ref last) || last.Stamp != previous)
                    throw new InvalidDataException();
                end = Stopwatch.GetTimestamp();
            } while (end - start < 60 * Stopwatch.Frequency);
            return (start, end);
        }
        finally
        {
            if (!UnhookWinEvent(hook)) throw new InvalidDataException();
            GC.KeepAlive(changed);
        }
    }

    internal Box Client()
    {
        Foreground();
        PointXY origin = new();
        if (!ClientToScreen(window, ref origin) || !GetClientRect(window, out var rect))
            throw new InvalidDataException();
        return new(origin.X, origin.Y, rect.Right, rect.Bottom);
    }

    internal void Resize(int width, int height)
    {
        var client = Client();
        if (!GetWindowRect(window, out var bounds) || !SetWindowPos(window, 0, 0, 0,
            bounds.Right - bounds.Left + width - client.Width,
            bounds.Bottom - bounds.Top + height - client.Height, 6)) throw new InvalidDataException();
        Thread.Sleep(500);
        if (Client().Width != width || Client().Height != height) throw new InvalidDataException();
    }

    internal void Move(int x, int y)
    {
        Foreground();
        if (!SetCursorPos(x, y) || GetAncestor(WindowFromPoint(new() { X = x, Y = y }), 2) != window)
            throw new InvalidDataException();
    }

    long Send(params Event[] events)
    {
        Foreground();
        long stamp = Stopwatch.GetTimestamp();
        foreach (ref Event e in events.AsSpan())
            if (e.Type == 1) e.KeyTag = stamp; else e.MouseTag = stamp;
        if (SendInput((uint)events.Length, events, 40) != events.Length) throw new InvalidDataException();
        return stamp;
    }

    internal long Click(AutomationElement control)
    {
        // Reveal only a requested action, before timing its dispatch. A cached
        // name or rectangle alone does not prove the target can be activated.
        if (control.Current.IsOffscreen)
        {
            ((ScrollItemPattern)control.GetCurrentPattern(ScrollItemPattern.Pattern)).ScrollIntoView();
            Thread.Sleep(350);
        }
        void Aim()
        {
            var client = Client();
            if (!control.Current.IsEnabled || control.Current.IsOffscreen || !control.TryGetClickablePoint(out var point)
                || !control.Current.BoundingRectangle.Contains(point) ||
                !new System.Windows.Rect(client.X, client.Y, client.Width, client.Height).Contains(point))
                throw new InvalidDataException();
            Move((int)point.X, (int)point.Y);
        }
        Aim();
        Thread.Sleep(80);
        Aim();
        return Send(new() { MouseFlags = 2 }, new() { MouseFlags = 4 });
    }

    internal long Down() => Send(new Event { MouseFlags = 2 });

    // Always balance an injected down, including when a foreground or hit
    // check failed mid-hold. A changed foreground still invalidates the trial.
    internal long Up()
    {
        long stamp = Stopwatch.GetTimestamp();
        if (SendInput(1, [new Event { MouseFlags = 4, MouseTag = stamp }], 40) != 1) throw new InvalidDataException();
        Foreground();
        return stamp;
    }

    internal long Wheel(int delta) => Send(new Event { MouseFlags = 0x800, Wheel = delta });

    internal long Key(ushort key) => Send(new() { Type = 1, Key = key }, new() { Type = 1, Key = key, KeyFlags = 2 });

    internal long Clear() => Send(new() { Type = 1, Key = 17 }, new() { Type = 1, Key = 65 },
        new() { Type = 1, Key = 65, KeyFlags = 2 }, new() { Type = 1, Key = 17, KeyFlags = 2 },
        new() { Type = 1, Key = 8 }, new() { Type = 1, Key = 8, KeyFlags = 2 });

    internal void TogglePinyin()
    {
        // The disposable session starts with Microsoft Pinyin in English mode.
        // Shift changes conversion mode in the focused control, not the OS layout.
        if ((GetKeyboardLayout(GetWindowThreadProcessId(window, out _)) & 0xffff) != 0x0804)
            throw new InvalidDataException();
        Key(16);
        Thread.Sleep(120);
    }
}

using System.Security.Cryptography;
using System.Windows.Interop;
using System.Windows.Media.Imaging;

static class WindowIcons
{
    [DllImport("user32")] static extern nint GetForegroundWindow();
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(nint window, out uint pid);
    [DllImport("user32")] static extern bool SetProcessDpiAwarenessContext(nint value);
    [DllImport("user32")] static extern int GetSystemMetrics(int index);

    internal static void Inspect(string path, string expectedHash)
    {
        if (RuntimeInformation.ProcessArchitecture != Architecture.X64 || !Environment.UserInteractive ||
            Console.IsInputRedirected || GetSystemMetrics(0x1000) != 0 || GetForegroundWindow() == 0 ||
            !SetProcessDpiAwarenessContext(-4)) throw new InvalidOperationException();
        if (!Path.IsPathFullyQualified(path) || Path.GetFileName(path) is not ("prompthub-native.exe" or "prompthub.exe"))
            throw new InvalidDataException();
        using var image = File.OpenRead(path);
        if (Convert.ToHexStringLower(SHA256.HashData(image)) != expectedHash) throw new InvalidDataException();
        ObserveIcons(path);
    }

    [DllImport("user32")] static extern uint GetDpiForWindow(nint window);
    [DllImport("user32")] static extern nint GetClassLongPtrW(nint window, int index);
    [DllImport("user32")] static extern nint SendMessageTimeoutW(nint window, uint message, nuint kind,
        nint dpi, uint flags, uint timeout, out nint result);

    // Observe the operator's launch, including installed and restored windows.
    // Never bring a window forward, change its icons or export desktop pixels.
    static void ObserveIcons(string path)
    {
        using var target = Process.GetProcessesByName(Path.GetFileNameWithoutExtension(path)).Single();
        if (!string.Equals(target.MainModule?.FileName, path, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException();
        long start = Stopwatch.GetTimestamp();
        do
        {
            target.Refresh();
            nint hwnd = target.MainWindowHandle;
            if (hwnd != 0 && GetForegroundWindow() == hwnd &&
                GetWindowThreadProcessId(hwnd, out uint pid) != 0 && pid == target.Id &&
                target.MainWindowTitle == "PromptHub")
            {
                uint dpi = GetDpiForWindow(hwnd);
                if (dpi == 0) throw new InvalidDataException();
                nint GetIcon(nuint kind)
                {
                    // WM_GETICON: ICON_SMALL, ICON_BIG and ICON_SMALL2 can all
                    // be null when the application relies on class icons.
                    if (SendMessageTimeoutW(hwnd, 0x7f, kind, (nint)dpi, 2, 1000, out var icon) == 0)
                        throw new TimeoutException();
                    return icon;
                }
                var small = Fingerprint(GetIcon(0));
                var large = Fingerprint(GetIcon(1));
                var small2 = Fingerprint(GetIcon(2));
                var classSmall = Fingerprint(GetClassLongPtrW(hwnd, -34));
                var classLarge = Fingerprint(GetClassLongPtrW(hwnd, -14));
                if (GetForegroundWindow() != hwnd || target.HasExited) throw new InvalidOperationException();
                Console.WriteLine($"DPI={dpi} small={small} large={large} small2={small2} " +
                    $"classSmall={classSmall} classLarge={classLarge}");
                return;
            }
            Thread.Sleep(75);
        } while (Stopwatch.GetElapsedTime(start) < TimeSpan.FromSeconds(15));
        throw new TimeoutException();
    }

    static string Fingerprint(nint icon)
    {
        if (icon == 0) return "absent";
        // WM_GETICON and GetClassLongPtr return borrowed handles.
        var pixels = Imaging.CreateBitmapSourceFromHIcon(icon, System.Windows.Int32Rect.Empty,
            BitmapSizeOptions.FromEmptyOptions());
        int stride = (pixels.PixelWidth * pixels.Format.BitsPerPixel + 7) / 8;
        byte[] bytes = new byte[stride * pixels.PixelHeight];
        pixels.CopyPixels(bytes, stride, 0);
        return $"{pixels.PixelWidth}x{pixels.PixelHeight}:{Convert.ToHexStringLower(SHA256.HashData(bytes))}";
    }
}

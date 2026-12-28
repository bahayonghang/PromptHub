using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

sealed record GpuiInstall(string delivery, string root, string desktop, string helper, string source,
    string exeSha256, string helperSha256, bool registered, bool installedPair);

// #60 supplies an independently reviewed discovery receipt. The recorder never
// discovers an install, redirects its profile, or starts an installed executable.
sealed record GpuiHandoff(string installationSha256, string processPath, string helperPath, string helperSha256,
    int pid, long startedUtcTicks, long window, bool visible, bool ownerMatches, bool testRoots, bool synthetic,
    string run, long launch, int size, string snapshotSha256, string databaseSha256);

sealed record GpuiPair(string adapter, string profile, string delivery, string source, string exeSha256,
    string helperSha256, string recorderSha256, string? installationSha256)
{
    internal void Check(string path, GpuiInstall? install)
    {
        if (adapter != "gpui" || profile != "release" || !Path.IsPathFullyQualified(path) ||
            !GpuiRelease.Hex(source, 40) || !GpuiRelease.Hex(exeSha256) || !GpuiRelease.Hex(helperSha256) ||
            !GpuiRelease.Hex(recorderSha256) || exeSha256 == helperSha256) throw new InvalidDataException();
        if (delivery == "development")
        {
            if (installationSha256 != null || install != null || Path.GetFileName(path) != "prompthub-native.exe")
                throw new InvalidDataException();
            return;
        }
        if (delivery is not ("nsis" or "msi") || !GpuiRelease.Hex(installationSha256) || install == null ||
            !install.registered || !install.installedPair || install.delivery != delivery || install.source != source ||
            install.exeSha256 != exeSha256 || install.helperSha256 != helperSha256 || install.desktop != path ||
            !Path.IsPathFullyQualified(install.root) || Path.GetFullPath(install.root) != install.root ||
            path != Path.Combine(install.root, "prompthub.exe") || install.helper != Path.Combine(install.root, "prompthub-helper.exe"))
            throw new InvalidDataException();
    }
}

static class GpuiRelease
{
    const string PlanHash = "f70d1060464ce355b418f17b2e67602a680bffb09ed59d4f24fe3a38eed48ca3";
    static readonly JsonSerializerOptions Strict = new() { AllowDuplicateProperties = false,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow, RespectRequiredConstructorParameters = true,
        RespectNullableAnnotations = true };
    [DllImport("user32")] static extern bool IsWindowVisible(nint window);
    [DllImport("powrprof")] static extern uint PowerGetActiveScheme(nint root, out nint scheme);
    [DllImport("kernel32")] static extern nint LocalFree(nint pointer);
    static string Power()
    {
        if (PowerGetActiveScheme(0, out var data) != 0) throw new InvalidDataException();
        try { return Marshal.PtrToStructure<Guid>(data).ToString("N"); }
        finally { LocalFree(data); }
    }

    internal static bool Hex(string? text, int count = 64) => text != null && text.Length == count &&
        text.All(c => char.IsAsciiDigit(c) || c is >= 'a' and <= 'f');
    static string Digest(Stream f) => Convert.ToHexStringLower(SHA256.HashData(f));
    static T Read<T>(string file, string? digest = null) where T : class
    {
        var bytes = File.ReadAllBytes(file);
        if (digest != null && Convert.ToHexStringLower(SHA256.HashData(bytes)) != digest) throw new InvalidDataException();
        return JsonSerializer.Deserialize<T>(bytes, Strict) ?? throw new InvalidDataException();
    }

    internal static readonly JsonElement Plan = LoadPlan();

    static JsonElement LoadPlan()
    {
        var bytes = Encoding.UTF8.GetBytes(File.ReadAllText(Path.Combine("migration", "native", "capture", "gpui-v3.json"))
            .Replace("\r\n", "\n"));
        if (Convert.ToHexStringLower(SHA256.HashData(bytes)) != PlanHash) throw new InvalidDataException();
        return JsonSerializer.Deserialize<JsonElement>(bytes, Strict);
    }

    static (int size, string snapshot, string database) Fixture(string path, Func<FileStream, bool> single)
    {
        var root = new DirectoryInfo(path);
        if (!Path.IsPathFullyQualified(path) || root.FullName != path || !string.Equals(root.Parent?.FullName,
            Path.TrimEndingDirectorySeparator(Path.GetTempPath()), StringComparison.OrdinalIgnoreCase) ||
            !Regex.IsMatch(root.Name, @"\Aprompthub-gpui-v3-[a-z0-9_]{8}\z") || root.Attributes.HasFlag(FileAttributes.ReparsePoint))
            throw new InvalidDataException();
        foreach (var (dir, names) in new[] { (path, new[] { "data", "fixture.json" }),
            (Path.Combine(path, "data"), new[] { "prompthub.db" }) })
        {
            var entries = new DirectoryInfo(dir).GetFileSystemInfos();
            if (entries.Any(f => f.Attributes.HasFlag(FileAttributes.ReparsePoint)) ||
                !entries.Select(f => f.Name).Order().SequenceEqual(names)) throw new InvalidDataException();
        }
        using var marker = File.OpenRead(Path.Combine(path, "fixture.json"));
        using var db = File.OpenRead(Path.Combine(path, "data", "prompthub.db"));
        var m = JsonSerializer.Deserialize<JsonElement>(marker, Strict);
        if (!single(db) || !single(marker) || m.GetProperty("version").GetInt32() != 3 || m.GetProperty("schema").GetInt32() != 8 ||
            m.GetProperty("seed").GetInt64() != 1735689600000 || m.GetProperty("databaseSha256").GetString() != Digest(db))
            throw new InvalidDataException();
        return (m.GetProperty("size").GetInt32(), m.GetProperty("snapshotSha256").GetString()!, m.GetProperty("databaseSha256").GetString()!);
    }

    internal static int Run(string[] args, Func<FileStream, bool> single)
    {
        string stage = "preflight";
        try
        {
            bool installed = args[0] == "--gpui-v3-installed";
            bool local = args[0] == "--gpui-core";
            if (args.Length != (installed ? 7 : 6) || RuntimeInformation.ProcessArchitecture != Architecture.X64 ||
                (!local && Console.IsInputRedirected) || !Hex(args[^2], 32) || !Path.IsPathFullyQualified(args[^1]) ||
                Environment.GetEnvironmentVariables().Keys.Cast<string>().Any(k => k.StartsWith("PROMPTHUB_", StringComparison.OrdinalIgnoreCase)
                    || k.StartsWith("WEBVIEW2_", StringComparison.OrdinalIgnoreCase))) throw new InvalidDataException();
            var plan = Plan;
            var pair = Read<GpuiPair>(args[1]);
            if (installed != (pair.delivery != "development") || installed && (!Hex(pair.installationSha256) || !Hex(args[4])))
                throw new InvalidDataException();
            var install = installed ? Read<GpuiInstall>(args[2], pair.installationSha256) : null;
            var handoff = installed ? Read<GpuiHandoff>(args[3], args[4]) : null;
            string app = handoff?.processPath ?? args[2];
            pair.Check(app, install);
            string dest = Path.GetFullPath(args[^1]);
            for (var dir = Directory.GetParent(dest); dir != null; dir = dir.Parent)
                if (dir.Attributes.HasFlag(FileAttributes.ReparsePoint) || File.Exists(Path.Combine(dir.FullName, ".git")) ||
                    Directory.Exists(Path.Combine(dir.FullName, ".git")) || string.Equals(dir.FullName, install?.root ?? args[3],
                    StringComparison.OrdinalIgnoreCase)) throw new InvalidDataException();
            using var recorder = File.OpenRead(typeof(GpuiRelease).Assembly.Location);
            using var exe = File.OpenRead(app);
            if (Digest(recorder) != pair.recorderSha256 || Digest(exe) != pair.exeSha256) throw new InvalidDataException();
            using var helper = new NativeRelease(pair.helperSha256, pair.source, "").PinPair(app, exe);
            if (!single(exe) || !single(helper)) throw new InvalidDataException();
            var display = Input.Display(local);
            using var desktop = local ? null : new Desktop(display.width, display.height);
            var power = Power();
            var (size, snapshotSha256, databaseSha256) = handoff == null ? Fixture(args[3], single) :
                (handoff.size, handoff.snapshotSha256, handoff.databaseSha256);
            if (!Hex(databaseSha256) || plan.GetProperty("snapshots").GetProperty(size.ToString()).GetString() != snapshotSha256)
                throw new InvalidDataException();
            var run = handoff?.run ?? Guid.NewGuid().ToString("N");
            if (!Hex(run, 32)) throw new InvalidDataException();
            var owners = new[] { "prompthub", "prompthub-native", "prompthub-helper" }.SelectMany(Process.GetProcessesByName).ToArray();
            if (handoff == null ? owners.Length != 0 : owners.Length != 1 || owners[0].Id != handoff.pid ||
                handoff.installationSha256 != pair.installationSha256 || handoff.helperPath != install!.helper ||
                handoff.helperSha256 != pair.helperSha256 || !handoff.visible || !handoff.ownerMatches || handoff.testRoots || !handoff.synthetic ||
                handoff.launch <= 0 || handoff.launch > Stopwatch.GetTimestamp()) throw new InvalidDataException();
            using var output = new StreamWriter(new FileStream(dest, FileMode.CreateNew, FileAccess.Write, FileShare.None)) { AutoFlush = true };
            stage = "startup";
            var start = new ProcessStartInfo(app) { UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(app)! };
            if (!installed) start.Environment["PROMPTHUB_TEST_APP_DATA_ROOT"] = args[3];
            long launch = handoff?.launch ?? Stopwatch.GetTimestamp();
            using var process = handoff == null ? Process.Start(start) ?? throw new InvalidDataException() : owners[0];
            long deadline = launch + Stopwatch.Frequency * plan.GetProperty("startupMs").GetInt32() / 1000;
            while (process.MainWindowHandle == 0 && Stopwatch.GetTimestamp() < deadline) { Thread.Yield(); process.Refresh(); }
            nint window = process.MainWindowHandle;
            if (!IsWindowVisible(window) || !string.Equals(process.MainModule?.FileName, app, StringComparison.OrdinalIgnoreCase) ||
                handoff != null && (handoff.window != (long)window || handoff.startedUtcTicks != process.StartTime.ToUniversalTime().Ticks))
                throw new InvalidDataException();
            uint dpi = local ? Input.WindowDpi(window) : 96;
            var input = new Input(window, process.Id, dpi);
            var environment = new { machine = args[^2], power, winBuild = Environment.OSVersion.Version.Build,
                cpuCount = Environment.ProcessorCount, memoryMiB = display.memory, gpuVendor = desktop?.Vendor, gpuDevice = desktop?.DeviceId,
                display.width, display.height, refreshHz = display.refresh, dpi, dotnet = Environment.Version.ToString() };
            var proof = handoff == null ? null : new { pair.installationSha256, receiptSha256 = args[4], processSha256 = pair.exeSha256,
                handoff.helperSha256, handoff.ownerMatches, handoff.visible, install!.registered, handoff.testRoots, install!.installedPair };
            string? method = local ? "gpui-core-readback-v1" : plan.GetProperty("method").GetString();
            var header = new { version = 3, method, run, planSha256 = PlanHash, size, snapshotSha256,
                databaseSha256, frequency = Stopwatch.Frequency, launch, environment, pair, installed = proof };
            var replay = new GpuiReplay(desktop, input, window, size, output,
                pair.source == plan.GetProperty("baseline").GetString());
            stage = "observation";
            long end = replay.Run(deadline, header, display.width, display.height, dpi);
            if (Power() != environment.power) throw new InvalidDataException();
            output.WriteLine(JsonSerializer.Serialize(new { complete = true, end }));
            return 0;
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            Console.Error.WriteLine($"Invalid GPUI capture: {stage} ({e.GetType().Name}). Keep partial records; exit the product normally.");
            if (e is InvalidDataException && e.Message is "cursor moved" or "target changed" or "hit chain changed")
                Console.Error.WriteLine(e.Message);
            return 1;
        }
    }
}

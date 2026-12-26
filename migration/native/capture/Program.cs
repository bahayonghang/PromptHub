using System.Security.Cryptography;
using System.Text.Json;
using System.Text.RegularExpressions;

if (args is ["self-test"]) return PixelChecks.Run();
if (args is not ["--disposable-release", var app, var digest, var fixture, var machine, var destination])
{
    Console.Error.WriteLine("Expected self-test or --disposable-release EXE SHA256 FIXTURE_ROOT MACHINE_ID NEW_JSONL");
    return 64;
}

string scope = "preflight";
try
{
    if (RuntimeInformation.ProcessArchitecture != Architecture.X64 ||
        Path.GetFullPath(destination).StartsWith(Path.TrimEndingDirectorySeparator(Path.GetFullPath(fixture)) +
            Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase) ||
        !Path.IsPathFullyQualified(app) || !Path.IsPathFullyQualified(destination) ||
        !string.Equals(Path.GetFileName(app), "prompthub.exe", StringComparison.OrdinalIgnoreCase) ||
        !Regex.IsMatch(machine, "^[0-9a-f]{32}$") || !Regex.IsMatch(digest, "^[0-9a-f]{64}$") ||
        Process.GetProcessesByName("prompthub").Length != 0 || Process.GetProcessesByName("prompthub-helper").Length != 0 ||
        Environment.GetEnvironmentVariable("PROMPTHUB_TEST_APP_DATA_ROOT") != null ||
        Environment.GetEnvironmentVariables().Keys.Cast<string>().Any(k => k.StartsWith("WEBVIEW2_", StringComparison.OrdinalIgnoreCase)))
        throw new InvalidDataException();
    for (var parent = Directory.GetParent(destination); parent != null; parent = parent.Parent)
        if (Directory.Exists(Path.Combine(parent.FullName, ".git")) || File.Exists(Path.Combine(parent.FullName, ".git")) ||
            parent.Attributes.HasFlag(FileAttributes.ReparsePoint)) throw new InvalidDataException();
    using var executable = File.OpenRead(app);
    using var recorder = File.OpenRead(typeof(Trace).Assembly.Location);
    string recorderSha256 = Hex(SHA256.HashData(recorder));
    if (Hex(SHA256.HashData(executable)) != digest) throw new InvalidDataException();
    var (manifest, manifestHash, build) = Fixture(fixture);
    var display = Input.Display();
    using var desktop = new Desktop(display.width, display.height);
    using var output = new StreamWriter(new FileStream(destination, FileMode.CreateNew, FileAccess.Write, FileShare.None))
        { AutoFlush = true };
    var trace = new Trace(desktop, output);
    var launch = new ProcessStartInfo(app) { UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(app)! };
    launch.Environment["PROMPTHUB_TEST_APP_DATA_ROOT"] = fixture;
    scope = "startup";
    trace.BeginCold();
    long start = Stopwatch.GetTimestamp();
    using var process = Process.Start(launch) ?? throw new InvalidOperationException();
    if (!SpinWait.SpinUntil(() => { process.Refresh(); return process.MainWindowHandle != 0; }, 15000))
        throw new InvalidDataException();
    nint window = process.MainWindowHandle;
    var input = new Input(window);
    Library Read() => new(window, input);
    Thread.Sleep(2000);
    var initial = Read();
    if (input.Client() is not { Width: 1200, Height: 800 }) throw new InvalidDataException();
    string webview = Process.GetProcessesByName("msedgewebview2")
        .Select(p => p.MainModule!.FileVersionInfo.FileVersion!).Distinct().Single();
    if (!Regex.IsMatch(webview, @"^[0-9]{1,6}(\.[0-9]{1,6}){3}$")) throw new InvalidDataException();
    output.WriteLine(JsonSerializer.Serialize(new {
        version = 2, build, exeSha256 = digest, method = "uia-sendinput-dxgi-v2", frequency = Stopwatch.Frequency,
        size = manifest.GetProperty("size"), snapshotSha256 = manifest.GetProperty("snapshotSha256"),
        manifestSha256 = manifestHash,
        environment = new {
            machine, os = "windows", arch = "x86_64", winBuild = Environment.OSVersion.Version.Build,
            cpuCount = Environment.ProcessorCount, memoryMiB = display.memory, gpuVendor = desktop.Vendor,
            gpuDevice = desktop.DeviceId, refreshHz = display.refresh, dpi = 96, display.width, display.height, webview,
            recorderSha256, dotnet = Environment.Version.ToString()
        }
    }));
    var cases = manifest.GetProperty("cases").EnumerateArray().ToArray();
    var first = cases[0].GetProperty("actions")[0];
    trace.FinishCold(start, initial, first, Read, () => {
        input.Resize(800, 600);
        var minimum = Read();
        minimum.Result.Expect(first);
        return minimum.Window();
    });
    input.Resize(1200, 800);
    foreach (var scenario in cases.Skip(1))
    {
        string name = scenario.GetProperty("id").GetString()!;
        var steps = scenario.GetProperty("actions").EnumerateArray().ToArray();
        var action = steps[^1];
        var spec = action.GetProperty("input");
        string kind = spec.GetProperty("kind").GetString()!, value = spec.GetProperty("value").GetString()!;
        bool search = kind is "type" or "ime";
        for (int run = 0; run <= 3; run++)
        {
            int count = run == 0 ? 10 : kind == "scroll" ? 1 : 100;
            for (int index = 1; index <= count; index++)
            {
                scope = $"{name} run {run} action {index}";
                var source = Read();
                if (kind == "scroll")
                {
                    source.Result.Expect(steps[^2]);
                    trace.Scroll(input, source, action, run, index, Read);
                    source.Top();
                    continue;
                }
                source.Result.Expect(steps[0]);
                source.CheckAnchor();
                if (name == "grid-list")
                {
                    source.Click("Grid view");
                    Thread.Sleep(350);
                    source = Read();
                }
                source.Result.Expect(steps[^2]);
                source.CheckAnchor();
                if (search) source.FocusSearch();
                if (kind == "ime") input.TogglePinyin();
                long Activate() => kind switch {
                    "type" => Type(input, value),
                    "ime" => Type(input, spec.GetProperty("pinyin").GetString()! + " "),
                    "layout" => source.Click(value == "grid" ? "Grid view" : "List view"),
                    "folder" or "tag" => source.Click(value),
                    "favorite" => source.Click("Favorites"),
                    _ => throw new InvalidDataException()
                };
                var target = trace.Action(name, action, run, index, source, Activate,
                    () => new Library(window, input, search ? value : ""), search);
                if (search)
                {
                    if (kind == "ime") input.TogglePinyin();
                    input.Clear();
                }
                else if (kind != "layout") target.Click("All prompts");
                else if (value == "grid") target.Click("List view");
                Thread.Sleep(450);
            }
        }
    }
    output.WriteLine(JsonSerializer.Serialize(new { complete = true, end = Stopwatch.GetTimestamp() }));
    Console.WriteLine("Recorded. Exit the product including tray before switching roots. Offline validation required.");
    return 0;
}
catch (Exception error) when (error is not OutOfMemoryException)
{
    // Paths, accessibility-provider strings and exception messages are private.
    Console.Error.WriteLine($"Capture invalid at {scope} ({error.GetType().Name}). Preserve partial output; do not resume.");
    return 1;
}

static long Type(Input input, string keys)
{
    long stamp = 0;
    foreach (char c in keys)
    {
        if (c != ' ' && !char.IsAsciiLetterLower(c)) throw new InvalidDataException();
        if (stamp != 0) Thread.Sleep(10);
        stamp = input.Key(char.ToUpperInvariant(c));
    }
    return stamp;
}

static string Hex(byte[] bytes) => Convert.ToHexStringLower(bytes);

static (JsonElement, string, string) Fixture(string path)
{
    if (!Path.IsPathFullyQualified(path)) throw new InvalidDataException();
    var root = new DirectoryInfo(path);
    if (!string.Equals(root.Parent?.FullName, Path.TrimEndingDirectorySeparator(Path.GetTempPath()),
                       StringComparison.OrdinalIgnoreCase) || !Regex.IsMatch(root.Name, "^prompthub-native-v1-[a-z0-9_]{8}$") ||
        root.Attributes.HasFlag(FileAttributes.ReparsePoint)) throw new InvalidDataException();
    foreach (var (dir, names) in new[] {
        (path, new[] { "data", "fixture.json" }), (Path.Combine(path, "data"), new[] { "prompthub.db" }) })
    {
        var files = new DirectoryInfo(dir).GetFileSystemInfos();
        if (files.Any(f => f.Attributes.HasFlag(FileAttributes.ReparsePoint)) ||
            !files.Select(f => f.Name).Order().SequenceEqual(names)) throw new InvalidDataException();
    }
    var strict = new JsonSerializerOptions { AllowDuplicateProperties = false };
    var native = Path.Combine("migration", "native");
    var inventory = JsonSerializer.Deserialize<JsonElement>(File.ReadAllBytes(Path.Combine(native, "inventory.json")), strict);
    string build = inventory.GetProperty("commit").GetString() ?? "";
    if (!Regex.IsMatch(build, @"\A[0-9a-f]{40}\z")) throw new InvalidDataException();

    var marker = JsonSerializer.Deserialize<JsonElement>(File.ReadAllBytes(Path.Combine(path, "fixture.json")), strict);
    var size = marker.GetProperty("size").GetInt32();
    if (size is not (25 or 10000)) throw new InvalidDataException();
    byte[] raw = File.ReadAllBytes(Path.Combine(native, "fixtures", "v1", $"{size}.json"));
    var manifest = JsonSerializer.Deserialize<JsonElement>(raw, strict);
    if (manifest.GetProperty("reference").GetString() != build ||
        manifest.GetProperty("size").GetInt32() != size || manifest.GetProperty("version").GetInt32() != 1 ||
        manifest.GetProperty("schema").GetInt32() != 8 ||
        !Regex.IsMatch(manifest.GetProperty("snapshotSha256").GetString() ?? "", @"\A[0-9a-f]{64}\z"))
        throw new InvalidDataException();
    foreach (string key in new[] { "size", "seed", "snapshotSha256", "schema", "version" })
        if (!JsonElement.DeepEquals(manifest.GetProperty(key), marker.GetProperty(key))) throw new InvalidDataException();
    using var db = File.OpenRead(Path.Combine(path, "data", "prompthub.db"));
    if (!SingleLink(db) || Hex(SHA256.HashData(db)) != marker.GetProperty("databaseSha256").GetString())
        throw new InvalidDataException();
    return (manifest, Hex(SHA256.HashData(raw)), build);
}

static unsafe bool SingleLink(FileStream file)
{
    [DllImport("kernel32.dll")]
    static extern bool GetFileInformationByHandle(Microsoft.Win32.SafeHandles.SafeFileHandle handle, uint* info);
    uint* info = stackalloc uint[13]; // BY_HANDLE_FILE_INFORMATION: nNumberOfLinks at byte 40.
    return GetFileInformationByHandle(file.SafeFileHandle, info) && info[10] == 1;
}

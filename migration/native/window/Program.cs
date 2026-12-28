using System.Globalization;
using System.Security.Cryptography;

// PowerShell, checkout root, Windows x64 .NET 10 Desktop, fixtures/README.md prerequisites:
// dotnet run --project migration/native/window -c Release --artifacts-path (Join-Path $env:TEMP ([guid]::NewGuid())) -- self-test
// For an authorized disposable English Windows session ONLY, replace self-test with:
// --disposable-release $absoluteReleaseExe $approvedLowercaseSha256
// Use a private temp outside Git. Leave the local desktop unlocked, unobstructed and idle.
string stage = "self-test";
try
{
    if (args is ["self-test"])
    {
        SmokeChecks.Run();
        Console.WriteLine("Window validation checks passed (no desktop).");
        return 0;
    }
    if (args is ["--disposable-icons", var executablePath, var expectedHash])
    {
        stage = "foreground icon inspection";
        Window.RequireDesktop();
        if (!Path.IsPathFullyQualified(executablePath) ||
            Path.GetFileName(executablePath) is not ("prompthub-native.exe" or "prompthub.exe"))
            throw new InvalidDataException();
        using var image = File.OpenRead(executablePath);
        if (Convert.ToHexStringLower(SHA256.HashData(image)) != expectedHash) throw new InvalidDataException();
        Window.ObserveIcons(executablePath);
        return 0;
    }
    if (args is not ["--disposable-release", var app, var digest])
    {
        Console.Error.WriteLine("Expected self-test, --disposable-icons EXE SHA256 or --disposable-release EXE SHA256.");
        return 64;
    }

    stage = "preflight";
    if (!Path.IsPathFullyQualified(app) || Path.GetFileName(app) != "prompthub-native.exe" ||
        Directory.GetParent(app)?.Name != "release" || Environment.GetEnvironmentVariable(Roots.Override) != null ||
        CultureInfo.CurrentUICulture.TwoLetterISOLanguageName != "en" ||
        Process.GetProcessesByName("prompthub-native").Length != 0 ||
        Process.GetProcessesByName("prompthub").Length != 0 ||
        Process.GetProcessesByName("prompthub-helper").Length != 0) throw new InvalidDataException();
    Window.RequireDesktop();
    using var executable = File.OpenRead(app);
    if (Convert.ToHexStringLower(SHA256.HashData(executable)) != digest) throw new InvalidDataException();
    for (var dir = new DirectoryInfo(Path.GetTempPath()); dir != null; dir = dir.Parent)
        if (dir.Attributes.HasFlag(FileAttributes.ReparsePoint) || Path.Exists(Path.Combine(dir.FullName, ".git")))
            throw new InvalidDataException();

    var sandbox = Directory.CreateTempSubdirectory("ph-window-");
    foreach (var library in new[] { Library.Sample, Library.Empty, Library.Broken })
    {
        stage = $"{library}: prepare";
        var root = Roots.Prepare(sandbox, library);
        var launch = new ProcessStartInfo(app) {
            WorkingDirectory = Path.GetDirectoryName(app)!, UseShellExecute = false,
            RedirectStandardError = true, RedirectStandardOutput = true
        };
        launch.Environment[Roots.Override] = root;
        stage = $"{library}: initial state";
        using var process = Process.Start(launch) ?? throw new InvalidOperationException();
        var drain = Task.WhenAll(process.StandardError.BaseStream.CopyToAsync(Stream.Null),
            process.StandardOutput.BaseStream.CopyToAsync(Stream.Null));
        var window = new Window(process, library);
        window.Await(null);
        stage = $"{library}: ownership";
        if (library == Library.Broken) Roots.RequireBroken(root);
        else
        {
            Owner.Expect(root, held: true);
            stage = $"{library}: refresh focus";
            window.Tab();
            window.Await(Observation.RefreshName);
            stage = $"{library}: refresh result";
            window.Space();
            window.Await(Observation.RefreshName, refreshed: true);
        }

        stage = $"{library}: quit focus";
        window.Tab();
        window.Await(Observation.QuitName, refreshed: library != Library.Broken);
        stage = $"{library}: quit";
        window.Space();
        if (!process.WaitForExit(10000) || process.ExitCode != 0 || !drain.Wait(5000))
            throw new InvalidOperationException();
        stage = $"{library}: release";
        Owner.Expect(root, held: false);
        if (library == Library.Broken) Roots.RequireBroken(root);
        else if (!File.Exists(Path.Combine(root, "data", "prompthub.db"))) throw new InvalidDataException();
        Console.WriteLine($"{library}: passed.");
    }
    stage = "cleanup";
    sandbox.Delete(recursive: true);
    return 0;
}
catch (Exception error) when (error is not OutOfMemoryException)
{
    // Never print a path, provider text, process output or user identity. Leave
    // the disposable tree intact on failure; a process may still own it.
    Console.Error.WriteLine($"Window check failed at {stage} ({error.GetType().Name}). Exit any test window before disposal.");
    return 1;
}

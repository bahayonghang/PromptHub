using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Microsoft.Win32.SafeHandles;

static class Roots
{
    internal const string Override = "PROMPTHUB_TEST_APP_DATA_ROOT";
    static readonly string Fixtures = Path.Combine("migration", "native", "fixtures");

    internal static string Prepare(DirectoryInfo sandbox, Library library)
    {
        if (library == Library.Sample)
        {
            // Only the pinned generator can supply a sample. Keep its stdout private.
            var start = new ProcessStartInfo("python") {
                ArgumentList = { "-I", "-B", "-X", "utf8", Path.Combine(Fixtures, "generate.py"), "--size", "25" },
                UseShellExecute = false, RedirectStandardError = true, RedirectStandardOutput = true,
                StandardOutputEncoding = Encoding.UTF8
            };
            foreach (var key in new[] { "TEMP", "TMP", "TMPDIR" }) start.Environment[key] = sandbox.FullName;
            start.Environment.Remove("CARGO_TARGET_DIR");
            using var generator = Process.Start(start) ?? throw new InvalidOperationException();
            var drain = generator.StandardError.BaseStream.CopyToAsync(Stream.Null);
            var path = generator.StandardOutput.ReadToEnd().TrimEnd('\r', '\n');
            generator.WaitForExit();
            drain.GetAwaiter().GetResult();
            if (generator.ExitCode != 0) throw new InvalidDataException();
            ValidateSample(sandbox, path);
            return path;
        }

        var root = sandbox.CreateSubdirectory(library.ToString());
        RequireOnly(root.FullName);
        if (library == Library.Broken)
        {
            var data = root.CreateSubdirectory("data");
            File.WriteAllText(Path.Combine(data.FullName, "data-path.json"), "{");
        }
        return root.FullName;
    }

    internal static void RequireBroken(string path)
    {
        string data = Path.Combine(path, "data");
        RequireOnly(data, "data-path.json");
        if (!File.ReadAllBytes(Path.Combine(data, "data-path.json")).AsSpan().SequenceEqual("{"u8))
            throw new InvalidDataException();
    }

    internal static void ValidateSample(DirectoryInfo sandbox, string path)
    {
        if (!Path.IsPathFullyQualified(path) ||
            !string.Equals(Path.GetDirectoryName(path), sandbox.FullName, StringComparison.OrdinalIgnoreCase) ||
            !Regex.IsMatch(Path.GetFileName(path), @"\Aprompthub-native-v1-[a-z0-9_]{8}\z"))
            throw new InvalidDataException();
        RequireOnly(path, "data", "fixture.json");
        var data = Path.Combine(path, "data");
        RequireOnly(data, "prompthub.db");

        using var markerFile = OpenSingle(Path.Combine(path, "fixture.json"));
        using var marker = JsonDocument.Parse(markerFile, new() { AllowDuplicateProperties = false });
        using var pin = JsonDocument.Parse(File.ReadAllBytes(Path.Combine(Fixtures, "v1", "25.json")));
        foreach (string key in new[] { "size", "seed", "version", "schema", "snapshotSha256" })
            if (!JsonElement.DeepEquals(marker.RootElement.GetProperty(key), pin.RootElement.GetProperty(key)))
                throw new InvalidDataException();
        using var db = OpenSingle(Path.Combine(data, "prompthub.db"));
        if (Convert.ToHexStringLower(SHA256.HashData(db)) != marker.RootElement.GetProperty("databaseSha256").GetString())
            throw new InvalidDataException();
    }

    static void RequireOnly(string path, params string[] expected)
    {
        var dir = new DirectoryInfo(path);
        if (dir.Attributes.HasFlag(FileAttributes.ReparsePoint)) throw new InvalidDataException();
        var entries = dir.GetFileSystemInfos();
        if (entries.Any(e => e.Attributes.HasFlag(FileAttributes.ReparsePoint)) ||
            !entries.Select(e => e.Name).Order(StringComparer.Ordinal).SequenceEqual(expected))
            throw new InvalidDataException();
    }

    [StructLayout(LayoutKind.Explicit, Size = 52)]
    struct FileInfoByHandle { [FieldOffset(40)] public uint Links; }
    [DllImport("kernel32")]
    static extern bool GetFileInformationByHandle(SafeFileHandle file, out FileInfoByHandle info);

    static FileStream OpenSingle(string path)
    {
        var file = File.OpenRead(path);
        if (GetFileInformationByHandle(file.SafeFileHandle, out var info) && info.Links == 1) return file;
        file.Dispose();
        throw new InvalidDataException();
    }
}

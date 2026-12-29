using System.Reflection.PortableExecutable;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

// The release maintainer supplies trusted build/digest associations, not paths
// to a helper to discover or execute. Keep both images pinned through capture.
static class NativeRelease
{
    internal static FileStream PinPair(string path, FileStream desktop, string helperSha256)
    {
        var directory = new FileInfo(path).Directory ?? throw new InvalidDataException();
        for (var parent = directory; parent != null; parent = parent.Parent)
            if (parent.Attributes.HasFlag(FileAttributes.ReparsePoint) || Directory.Exists(Path.Combine(parent.FullName, ".git")) ||
                File.Exists(Path.Combine(parent.FullName, ".git"))) throw new InvalidDataException();
        string helperPath = Path.Combine(directory.FullName, "prompthub-helper.exe");
        if (File.GetAttributes(path).HasFlag(FileAttributes.ReparsePoint) ||
            File.GetAttributes(helperPath).HasFlag(FileAttributes.ReparsePoint)) throw new InvalidDataException();
        var helper = File.OpenRead(helperPath);
        try
        {
            if (Convert.ToHexStringLower(SHA256.HashData(helper)) != helperSha256 ||
                VersionOf(desktop, "desktop:") != VersionOf(helper, "helper:")) throw new InvalidDataException();
            return helper;
        }
        catch { helper.Dispose(); throw; }
    }

    static string VersionOf(FileStream image, string role)
    {
        image.Position = 0;
        using var pe = new PEReader(image, PEStreamOptions.LeaveOpen);
        var section = pe.PEHeaders.SectionHeaders.Single(s => s.Name == ".phid");
        if (pe.PEHeaders.CoffHeader.Machine != Machine.Amd64 || pe.PEHeaders.IsDll ||
            section.VirtualSize is < 1 or > 96 || section.SizeOfRawData < section.VirtualSize)
            throw new InvalidDataException();
        var marker = pe.GetSectionData(section.VirtualAddress).GetContent(0, section.VirtualSize);
        return Version(Encoding.ASCII.GetString(marker.AsSpan()), role);
    }

    internal static string Version(string marker, string role)
    {
        if (!marker.StartsWith(role, StringComparison.Ordinal) ||
            !Regex.IsMatch(marker[role.Length..], @"\A[0-9]+\.[0-9]+\.[0-9]+\z")) throw new InvalidDataException();
        return marker[role.Length..];
    }
}

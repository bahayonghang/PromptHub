using System.Reflection.PortableExecutable;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

// The release maintainer supplies trusted build/digest associations, not paths
// to a helper to discover or execute. Keep both images pinned through capture.
sealed record NativeRelease(string HelperSha256, string Build, string Reference)
{
    internal const string Method = "nsh-uia-sendinput-dxgi-v2";
    const string Pin = "4223c27d85e8c1bfb6db522704b8c10c7ef28c08";

    internal void VerifyInputs(string reference, int size, byte[] raw)
    {
        if (Reference != Pin || reference != Pin || !Regex.IsMatch(Build, @"\A[0-9a-f]{40}\z") ||
            Build == Pin || !Regex.IsMatch(HelperSha256, @"\A[0-9a-f]{64}\z")) throw new InvalidDataException();
        // #19 permits LF and CRLF checkouts. Keep the actual byte digest in the
        // header, but pin the actions too, not merely the fixture database.
        var expected = size switch {
            25 => "da396cca05d623aa73b7b8226f515d0383118326abf2acac453edd472b10ccd8",
            10000 => "4a0dd3534d750adbbc8cc2a63cf97dcb7ca73ef9e39650895ad670f683ef5f34",
            _ => throw new InvalidDataException()
        };
        byte[] lf = Encoding.UTF8.GetBytes(Encoding.UTF8.GetString(raw).Replace("\r\n", "\n"));
        if (Convert.ToHexStringLower(SHA256.HashData(lf)) != expected) throw new InvalidDataException();
    }

    internal FileStream PinPair(string path, FileStream desktop)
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
            if (Convert.ToHexStringLower(SHA256.HashData(helper)) != HelperSha256 ||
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

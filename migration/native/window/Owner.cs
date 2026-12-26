using Microsoft.Win32.SafeHandles;
using System.Security.Cryptography;
using System.Security.Principal;
using System.Text;

// Match crates/core/src/ownership: presence of the named object (not a thread's
// mutex wait state) is the claim. Never keep a probe handle across Quit.
static class Owner
{
    [DllImport("kernel32", CharSet = CharSet.Unicode)]
    static extern SafeFileHandle CreateFile(string path, uint access, uint share, nint security,
        uint disposition, uint flags, nint template);
    [DllImport("kernel32", CharSet = CharSet.Unicode)]
    static extern uint GetFinalPathNameByHandle(SafeFileHandle dir, [Out] char[] path, uint capacity, uint flags);

    internal static void Expect(string root, bool held)
    {
        using var dir = CreateFile(root, 0, 7, 0, 3, 0x02000000, 0); // OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS
        char[] buffer = new char[260];
        uint length = GetFinalPathNameByHandle(dir, buffer, (uint)buffer.Length, 0);
        if (length < 7 || length >= buffer.Length || !buffer.AsSpan().StartsWith(@"\\?\") || buffer[5] != ':')
            throw new InvalidDataException();
        using var current = WindowsIdentity.GetCurrent();
        string sid = current.User?.Value ?? throw new InvalidOperationException();
        using var sha = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        sha.AppendData(Encoding.UTF8.GetBytes(sid));
        sha.AppendData([0]);
        sha.AppendData(MemoryMarshal.AsBytes(buffer.AsSpan(4, (int)length - 4)));
        string name = @"Global\PromptHub.Database." + Convert.ToHexStringLower(sha.GetHashAndReset());
        using var probe = new Mutex(false, name, out bool created);
        if (created == held) throw new InvalidOperationException();
    }
}

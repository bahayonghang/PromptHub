if (args is ["self-test"])
{
    GpuiChecks.Run();
    return 0;
}
if (args is ["--disposable-icons", var path, var sha256])
{
    WindowIcons.Inspect(path, sha256);
    return 0;
}
if (args is ["--gpui-v3" or "--gpui-v3-installed" or "--gpui-core", ..])
    return GpuiRelease.Run(args, SingleLink);
Console.Error.WriteLine("Expected self-test, --disposable-icons EXE SHA256, --gpui-v3 or --gpui-core PINS EXE FIXTURE_ROOT MACHINE_ID NEW_JSONL; " +
    "--gpui-v3-installed PINS INSTALL HANDOFF HANDOFF_SHA256 MACHINE_ID NEW_JSONL");
return 64;

static unsafe bool SingleLink(FileStream file)
{
    [DllImport("kernel32.dll")]
    static extern bool GetFileInformationByHandle(Microsoft.Win32.SafeHandles.SafeFileHandle handle, uint* info);
    uint* info = stackalloc uint[13]; // BY_HANDLE_FILE_INFORMATION: nNumberOfLinks at byte 40.
    return GetFileInformationByHandle(file.SafeFileHandle, info) && info[10] == 1;
}

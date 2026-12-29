using System.Drawing.Imaging;

// Windows SDK: d3d11.h and dxgi1_2.h. Only hardware output duplication
// supplies presentation times. Separate desktop reads can veto, never time.
sealed unsafe class Desktop : IDisposable
{
    [DllImport("dwmapi.dll")]
    static extern int DwmFlush();

    internal static T Snapshot<T>(Box area, Func<long, Pixels, T> inspect, bool flush = true)
    {
        using var image = new Bitmap(area.Width, area.Height, PixelFormat.Format32bppRgb);
        using (var graphics = Graphics.FromImage(image))
        {
            if (flush && DwmFlush() != 0) throw new InvalidDataException();
            graphics.CopyFromScreen(area.X, area.Y, 0, 0, image.Size);
        }
        long stamp = Stopwatch.GetTimestamp();
        var bits = image.LockBits(new Rectangle(Point.Empty, image.Size), ImageLockMode.ReadOnly, image.PixelFormat);
        try { return inspect(stamp, new(bits.Scan0, bits.Stride, area.Width, area.Height, area.X, area.Y)); }
        finally { image.UnlockBits(bits); }
    }

    [DllImport("d3d11.dll")]
    static extern int D3D11CreateDevice(nint adapter, int driver, nint software, uint flags,
        nint levels, uint count, uint sdk, out nint device, out uint feature, out nint context);

    [StructLayout(LayoutKind.Sequential)]
    struct Texture
    {
        public uint Width, Height, Mips, Array, Format, Samples, Quality, Usage, Bind, Cpu, Misc;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct FrameInfo
    {
        public long Present, Mouse;
        public uint Accumulated, Coalesced, Protected, X, Y, Visible, Metadata, Shape;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Mapping { public nint Data; public int Pitch, Depth; }

    static nint Slot(nint obj, int index) => (*(nint**)obj)[index];
    static void Check(int hr) => Marshal.ThrowExceptionForHR(hr);

    static nint Query(nint obj, Guid id)
    {
        nint result;
        Check(((delegate* unmanaged[Stdcall]<nint, Guid*, nint*, int>)Slot(obj, 0))(obj, &id, &result));
        return result;
    }

    readonly nint device, context, duplication;
    nint staging;
    readonly Thread pump;
    readonly Lock gate = new();
    volatile bool stop;
    bool failed, ready;
    long drained;
    Action<long, Pixels>? observe;
    internal readonly int Width, Height;
    internal readonly uint Vendor, DeviceId;

    internal Desktop(int width, int height)
    {
        Width = width;
        Height = height;
        Check(D3D11CreateDevice(0, 1, 0, 0, 0, 0, 7, out device, out _, out context));
        nint dxgi = Query(device, new("54ec77fa-1377-44e6-8c32-88fd5f44c84c")); // IDXGIDevice
        nint adapter, output, duplicate;
        Check(((delegate* unmanaged[Stdcall]<nint, nint*, int>)Slot(dxgi, 7))(dxgi, &adapter));
        uint* description = stackalloc uint[128]; // DXGI_ADAPTER_DESC starts with WCHAR[128].
        Check(((delegate* unmanaged[Stdcall]<nint, uint*, int>)Slot(adapter, 8))(adapter, description));
        Vendor = description[64];
        DeviceId = description[65];
        Check(((delegate* unmanaged[Stdcall]<nint, uint, nint*, int>)Slot(adapter, 7))(adapter, 0, &output));
        nint output1 = Query(output, new("00cddea8-939b-4b83-a340-a685226666cc")); // IDXGIOutput1
        Check(((delegate* unmanaged[Stdcall]<nint, nint, nint*, int>)Slot(output1, 22))(output1, device, &duplicate));
        duplication = duplicate;
        foreach (var item in new[] { output1, output, adapter, dxgi }) Marshal.Release(item);
        pump = new Thread(Read) { IsBackground = true };
        pump.Start();
        if (!SpinWait.SpinUntil(() => { lock (gate) return ready || failed; }, 3000))
            throw new InvalidDataException();
        if (failed) throw new InvalidDataException();
    }

    // Wait for an acquire started after the last observation to finish, so
    // detaching cannot discard a pending regression or accumulated frame.
    internal void Drain(long fence)
    {
        if (!SpinWait.SpinUntil(() => Volatile.Read(ref drained) > fence, 1000)) throw new InvalidDataException();
        lock (gate)
            if (failed) throw new InvalidDataException();
    }

    internal void Finish()
    {
        Drain(Stopwatch.GetTimestamp());
        lock (gate)
        {
            if (failed) throw new InvalidDataException();
            observe = null;
        }
    }

    internal void Observe(Action<long, Pixels> callback)
    {
        lock (gate)
        {
            if (failed) throw new InvalidDataException();
            observe = callback;
        }
    }

    void Read()
    {
        try
        {
            long began = 0;
            while (!stop)
            {
                Volatile.Write(ref drained, began);
                began = Stopwatch.GetTimestamp();
                FrameInfo info;
                nint resource;
                int hr = ((delegate* unmanaged[Stdcall]<nint, uint, FrameInfo*, nint*, int>)Slot(duplication, 8))
                    (duplication, 50, &info, &resource);
                if (hr == unchecked((int)0x887A0027)) continue; // DXGI_ERROR_WAIT_TIMEOUT
                Check(hr);
                try
                {
                    if (info.Present == 0) continue; // pointer-only updates
                    lock (gate)
                    {
                        if (observe != null)
                        {
                            if (info.Accumulated != 1 || info.Protected != 0) throw new InvalidDataException();
                            Map(resource, info.Present, observe);
                        }
                        ready = true;
                    }
                }
                finally
                {
                    Marshal.Release(resource);
                    Check(((delegate* unmanaged[Stdcall]<nint, int>)Slot(duplication, 14))(duplication));
                }
            }
        }
        catch (Exception e) when (e is ExternalException or InvalidDataException or ArgumentException)
        {
            lock (gate) failed = true;
        }
    }

    void Map(nint resource, long time, Action<long, Pixels> receive)
    {
        nint texture = Query(resource, new("6f15aaf2-d208-4e89-9ab4-489535d34f9c")); // ID3D11Texture2D
        try
        {
            if (staging == 0)
            {
                Texture desc;
                ((delegate* unmanaged[Stdcall]<nint, Texture*, void>)Slot(texture, 10))(texture, &desc);
                if (desc.Width != Width || desc.Height != Height || desc.Format != 87) throw new InvalidDataException();
                desc.Usage = 3; // D3D11_USAGE_STAGING
                desc.Cpu = 0x20000; // D3D11_CPU_ACCESS_READ
                desc.Bind = desc.Misc = 0;
                nint copy;
                Check(((delegate* unmanaged[Stdcall]<nint, Texture*, nint, nint*, int>)Slot(device, 5))
                    (device, &desc, 0, &copy));
                staging = copy;
            }
            ((delegate* unmanaged[Stdcall]<nint, nint, nint, void>)Slot(context, 47))(context, staging, texture);
            Mapping mapped;
            Check(((delegate* unmanaged[Stdcall]<nint, nint, uint, int, uint, Mapping*, int>)Slot(context, 14))
                (context, staging, 0, 1, 0, &mapped));
            try { receive(time, new(mapped.Data, mapped.Pitch, Width, Height)); }
            finally { ((delegate* unmanaged[Stdcall]<nint, nint, uint, void>)Slot(context, 15))(context, staging, 0); }
        }
        finally { Marshal.Release(texture); }
    }

    public void Dispose()
    {
        stop = true;
        pump.Join();
        foreach (var item in new[] { staging, duplication, context, device }) if (item != 0) Marshal.Release(item);
    }
}

// Count DXGI Presents, not desktop changes. In particular a renderer can
// submit the same pixels indefinitely without changing desktop duplication.
sealed class PresentCounter
{
    readonly Dictionary<uint, (ushort eventId, long tick)> active = new();
    readonly List<(long start, long stop)> pairs = new();
    bool invalid;

    internal void Observe(uint thread, long tick, ushort id, byte version, byte opcode, ushort task,
        int size, uint flagsOrResult)
    {
        if (task is not (9 or 14) && id is not (42 or 43 or 55 or 56)) return;
        int first = task == 9 ? 42 : task == 14 ? 55 : -1;
        if (version != 0 || tick <= 0 || first < 0) invalid = true;
        else if (id == first && opcode == 1)
        {
            // x64 v0: swap chain pointer, flags, sync interval, and two
            // 32-bit rect counts (plane fields for MPO). Reject probes.
            if (size != 24 || (flagsOrResult & 1) != 0 || !active.TryAdd(thread, (id, tick))) invalid = true;
        }
        else if (id == first + 1 && opcode == 2)
        {
            if (size != 4 || flagsOrResult != 0 || !active.Remove(thread, out var begin) ||
                begin.eventId != first || tick < begin.tick) invalid = true;
            else pairs.Add((begin.tick, tick));
        }
        else invalid = true;
    }

    internal int Count(long start, long end, bool lost)
    {
        if (lost || invalid || active.Count != 0 || end - start < 60 * Stopwatch.Frequency ||
            end - start > 61 * Stopwatch.Frequency || !pairs.Any(p => p.stop < start) || !pairs.Any(p => p.start > end))
            throw new InvalidDataException();
        int count = 0;
        foreach (var pair in pairs)
        {
            if (pair.stop < start || pair.start > end) continue;
            if (pair.start < start || pair.stop > end) throw new InvalidDataException();
            count++;
        }
        return count;
    }
}

// Windows x64 evntrace.h, evntcons.h and evntprov.h. Private random real-time
// session name; filter at source AND at consumption. Never open/stop an existing
// session, request stacks, create an ETL or retain raw event data.
static unsafe class PresentTrace
{
    static readonly Guid Dxgi = new("ca11c036-0102-4a2d-a6ad-f03cfed5d3c9");

    [StructLayout(LayoutKind.Explicit, Size = 1144)] // EVENT_TRACE_PROPERTIES and private name buffer
    struct Properties
    {
        [FieldOffset(0)] public uint Size;
        [FieldOffset(24)] public Guid Id;
        [FieldOffset(40)] public uint Clock;
        [FieldOffset(44)] public uint Flags;
        [FieldOffset(48)] public uint BufferSize;
        [FieldOffset(64)] public uint Mode;
        [FieldOffset(68)] public uint FlushTimer;
        [FieldOffset(88)] public uint EventsLost;
        [FieldOffset(96)] public uint LogBuffersLost;
        [FieldOffset(100)] public uint RealTimeBuffersLost;
        [FieldOffset(116)] public uint NameOffset;
    }

    [StructLayout(LayoutKind.Explicit, Size = 448)] // EVENT_TRACE_LOGFILEW
    struct Consumer
    {
        [FieldOffset(8)] public nint LoggerName;
        [FieldOffset(28)] public uint ProcessTraceMode;
        [FieldOffset(396)] public uint BuffersLost;
        [FieldOffset(416)] public uint EventsLost;
        [FieldOffset(424)] public nint Callback;
    }

    [StructLayout(LayoutKind.Explicit, Size = 112)] // EVENT_RECORD
    struct Record
    {
        [FieldOffset(8)] public uint Thread;
        [FieldOffset(12)] public uint Pid;
        [FieldOffset(16)] public long Timestamp;
        [FieldOffset(24)] public Guid Provider;
        [FieldOffset(40)] public ushort Id;
        [FieldOffset(42)] public byte Version;
        [FieldOffset(45)] public byte Opcode;
        [FieldOffset(46)] public ushort Task;
        [FieldOffset(86)] public ushort Length;
        [FieldOffset(96)] public byte* Data;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Filter { public ulong Address; public uint Size, Type; }
    [StructLayout(LayoutKind.Sequential)]
    struct Enable
    {
        public uint Version, Property, Control;
        public Guid Source;
        public Filter* Filters;
        public uint Count;
    }

    delegate void Receive(Record* record);
    [DllImport("advapi32", CharSet = CharSet.Unicode, ExactSpelling = true)] static extern uint StartTraceW(out ulong handle, string name, ref Properties options);
    [DllImport("advapi32")] static extern uint EnableTraceEx2(ulong handle, in Guid provider, uint control, byte level,
        ulong any, ulong all, uint timeout, ref Enable parameters);
    [DllImport("advapi32", ExactSpelling = true)] static extern ulong OpenTraceW(ref Consumer log);
    [DllImport("advapi32")] static extern uint ProcessTrace(ref ulong handle, uint count, nint from, nint to);
    [DllImport("advapi32")] static extern uint CloseTrace(ulong handle);
    [DllImport("advapi32", ExactSpelling = true)] static extern uint ControlTraceW(ulong handle, nint name,
        ref Properties options, uint control);

    internal static object Measure(Process process, Input input, Action exercise)
    {
        int target = process.Id;
        var counter = new PresentCounter();
        void OnRecord(Record* record)
        {
            if (record->Provider != Dxgi || record->Pid != target) return;
            uint value = uint.MaxValue;
            if (record->Data != null && record->Length >= 4)
            {
                if (record->Opcode == 2) value = *(uint*)record->Data;
                else if (record->Length >= 12) value = *(uint*)(record->Data + 8);
            }
            counter.Observe(record->Thread, record->Timestamp, record->Id, record->Version,
                record->Opcode, record->Task, record->Length, value);
        }
        Receive callback = OnRecord;
        var options = new Properties { Size = (uint)sizeof(Properties), Id = Guid.NewGuid(), Clock = 1,
            Flags = 0x20000, BufferSize = 64, Mode = 0x100, FlushTimer = 1, NameOffset = 120 };
        string name = $"PromptHub-Idle-{options.Id:N}";
        var log = new Consumer { ProcessTraceMode = 0x10000000 | 0x1000 | 0x100,
            Callback = Marshal.GetFunctionPointerForDelegate(callback) };
        long start, end;
        uint readerStatus = uint.MaxValue;
        ulong consumer = ulong.MaxValue;
        Thread? reader = null;
        fixed (char* loggerName = name)
        {
            log.LoggerName = (nint)loggerName;
            if (StartTraceW(out var handle, name, ref options) != 0) throw new InvalidDataException();
            try
            {
                consumer = OpenTraceW(ref log);
                if (consumer == ulong.MaxValue) throw new InvalidDataException();
                uint pid = (uint)target;
                var filter = new Filter { Address = (ulong)&pid, Size = sizeof(uint), Type = 0x80000004 }; // PID
                var enable = new Enable { Version = 2, Filters = &filter, Count = 1 };
                if (EnableTraceEx2(handle, Dxgi, 1, 5, 2, 0, 5000, ref enable) != 0) throw new InvalidDataException();
                reader = new Thread(() => {
                    readerStatus = ProcessTrace(ref consumer, 1, 0, 0);
                    GC.KeepAlive(callback);
                }) { IsBackground = true };
                reader.Start();
                // Known product redraws on BOTH sides prove the provider and
                // consumer were live; silence alone cannot certify zero.
                exercise();
                Thread.Sleep(2000);
                (start, end) = input.Idle();
                if (process.HasExited || !reader.IsAlive) throw new InvalidDataException();
                exercise();
            }
            finally
            {
                uint stop = ControlTraceW(handle, 0, ref options, 1); // STOP by owned handle only
                bool drained = reader == null || reader.Join(5000);
                uint close = consumer == ulong.MaxValue ? 0 : CloseTrace(consumer);
                GC.KeepAlive(callback);
                if (stop != 0 || !drained || close != 0 || readerStatus != 0) throw new InvalidDataException();
            }
        }
        bool lost = (options.EventsLost | options.LogBuffersLost | options.RealTimeBuffersLost |
            log.EventsLost | log.BuffersLost) != 0;
        int presents = counter.Count(start, end, lost);
        return new { start, end, foreground = true, dropped = 0, presents };
    }
}

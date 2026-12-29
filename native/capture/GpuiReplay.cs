using System.Text.Json;

sealed class GpuiReplay(Desktop? desktop, Input input, nint window, int size, StreamWriter output, bool baseline)
{
    readonly Dictionary<string, GpuiReference> queries = [];
    readonly Dictionary<(string, int), GpuiAttempt> singles = [];
    Box client;
    static long Now => Stopwatch.GetTimestamp();
    static long Ms(int value) => value * Stopwatch.Frequency / 1000;
    static long Duration(string key) => Ms(GpuiRelease.Plan.GetProperty(key).GetInt32());
    void Write(object row) => output.WriteLine(JsonSerializer.Serialize(row));
    static void Until(long at)
    {
        while (at - Now > Ms(20)) Thread.Sleep(1);
        while (Now < at) Thread.SpinWait(64);
    }

    bool Workbench => desktop == null && !baseline;

    GpuiView Read()
    {
        if (input.Client() != client) throw new InvalidDataException();
        return GpuiView.Read(window, input, baseline, Workbench);
    }

    object? timeout;
    object? startupProbe;

    // UIA can retire a cached descendant between FindAll and IsOffscreen
    // during a page swap. Discard that sample, never replay an input or
    // extend the original deadline. Stable reads and hit checks stay strict.
    internal static GpuiView? Transition(Func<GpuiView> read, long deadline)
    {
        try
        {
            var view = read();
            return Now < deadline ? view : null;
        }
        catch (System.Runtime.InteropServices.COMException error)
            when (error.HResult == unchecked((int)0x80040201)) { return null; } // UIA_E_ELEMENTNOTAVAILABLE
        catch (System.Windows.Automation.ElementNotAvailableException) { return null; }
    }

    GpuiView Await(string state, long deadline)
    {
        int reads = 0;
        GpuiView? last = null;
        Func<GpuiView> read = Read;
        while (Now < deadline)
        {
            var view = Transition(read, deadline);
            if (view == null) continue;
            last = view;
            reads++;
            if (view.State == "failure") throw new InvalidDataException();
            if (view.Matches(state, size))
            {
                view.Expect(state, size);
                return view;
            }
            Thread.Yield();
        }
        if (desktop == null) timeout = new { awaiting = state, reads, last = last?.Diagnostic };
        throw new TimeoutException();
    }

    internal static GpuiView Startup(Func<GpuiView> read, long deadline, bool local)
    {
        while (Now < deadline)
        {
            // A loading view may be replaced during the first UIA read.
            // Retry only the local sample, before any input, on its original clock.
            var view = local ? Transition(read, deadline) : read();
            if (view == null) continue;
            if (view.StartupEligible) return view;
            if (view.State == "failure") throw new InvalidDataException();
            Thread.Yield();
        }
        throw new TimeoutException();
    }

    void Activate(GpuiAttempt a, GpuiView view, long deadline)
    {
        var target = view.Target(a.Target);
        if (target.Enabled == a.Disabled || a.Search && !target.Focused) throw new InvalidDataException();
        a.Control = target;
        a.Aim = Now;
        if (!a.Search) (a.X, a.Y) = GpuiView.Hit(target, input, true);
        a.Ready = Now;
        if (a.Name != "startup")
        {
            a.Before = GpuiShot.Read(client);
            if (a.Target == "back" && a.Source is "general-on" or "general-off")
                Read().Expect(a.Source, size);
            if (a.Click) a.Hover = a.Before.Inspect(p => p.Hash(target.Area));
            if (!a.Search) GpuiView.Hit(target, input, false);
        }
        if (Now > deadline) throw new TimeoutException();
        Send(a, false);
    }

    void Send(GpuiAttempt a, bool burst)
    {
        if (a.Search)
        {
            a.Down = a.Activation = input.Key(char.ToUpperInvariant(a.Name[^1]));
            return;
        }
        if (a.Metric == "scroll")
        {
            a.Down = a.Activation = input.Wheel(-120);
            return;
        }
        var target = a.Control!;
        a.Down = input.Down();
        try
        {
            long release = a.Down + Duration("holdMs");
            Until(release - Ms(5));
            GpuiView.LiveHit(target, a.X, a.Y, Workbench);
            Until(release);
            // Read the held state at the end of the entire planned hold, without
            // waiting for a further refresh. Only a matching DXGI frame is timed.
            if (!burst) a.Held = Desktop.Snapshot(target.Area, (_, p) => p.Hash(target.Area), flush: false);
        }
        finally { a.Activation = input.Up(); }
    }

    static bool Moved(GpuiView source, GpuiView destination) =>
        string.CompareOrdinal(destination.Anchor, source.Anchor) > 0 ||
        destination.Anchor == source.Anchor && destination.FirstRow.Y < source.FirstRow.Y;

    void Verify(GpuiAttempt a, GpuiView source)
    {
        long deadline = a.Activation + Duration("timeoutMs");
        if (desktop == null && a.Name == "startup")
        {
            // A separate operator capture can identify visible text and controls
            // even when changing desktop glass prevents a whole-client match.
            object Sample()
            {
                if (input.Client() != client) throw new InvalidDataException();
                return Desktop.Snapshot(client, (at, p) => new { at, tiles = Tiles(client, p) });
            }
            var early = Sample();
            Until(a.Activation + Duration("confirmMs"));
            startupProbe = new { early, later = Sample() };
        }
        GpuiView view;
        do { view = Await(a.Outcome, deadline); }
        while (a.Metric == "scroll" && !Moved(source, view));
        a.Observed = view;
        var first = GpuiShot.Read(client);
        var reference = GpuiReference.From(first, view, a.Search);
        a.Checked = first.Tick;
        if (a.Disabled)
        {
            if (!a.Before!.Inspect(reference.Matches) || !a.Hover.AsSpan().SequenceEqual(a.Held))
                throw new InvalidDataException();
            a.ExpectDisabled(view, first);
        }
        Until(first.Tick + Duration("confirmMs"));
        var verify = Read();
        verify.Expect(a.Outcome, size);
        var last = GpuiShot.Read(client);
        if (a.Disabled) a.ExpectDisabled(verify, last);
        if (verify.Region != view.Region || verify.Detail != view.Detail || !last.Inspect(reference.Matches) ||
            a.Search && !last.Inspect(reference.Echo)) throw new InvalidDataException();
        a.Confirmed = last.Tick;
        if (a.Reference is { } prior && (!first.Inspect(prior.Matches) || a.Search && !first.Inspect(prior.Echo)))
            throw new InvalidDataException();
        a.Reference = reference;
        if (a.Search) queries[a.Name] = reference;
    }

    void Focus(List<long> setup)
    {
        var field = Await("library", Now + Duration("readyMs")).Target("search-input");
        GpuiView.Hit(field, input, true);
        setup.Add(input.Down());
        try { GpuiView.Hit(field, input, false); }
        finally { setup.Add(input.Up()); }
        long deadline = Now + Duration("readyMs");
        while (!Read().Target("search-input").Focused)
            if (Now > deadline) throw new TimeoutException();
    }

    // Anchor to the first down. The sealed timing run never reads a page
    // between activations. Local readbacks cannot extend the next deadline.
    internal static void Schedule(List<GpuiAttempt> attempts, JsonElement intervals, Action<GpuiAttempt, long> fire,
        Action<GpuiAttempt, GpuiAttempt, long>? observe = null)
    {
        long offset = 0;
        for (int i = 0; i < attempts.Count; i++)
        {
            if (i > 0)
            {
                offset += Ms(intervals[i-1].GetInt32());
                if (observe != null)
                {
                    long due = attempts[0].Down + offset;
                    var previous = attempts[i-1];
                    observe(previous, attempts[i], due);
                    if (previous.Checked is not long end || end >= due) throw new TimeoutException();
                }
            }
            fire(attempts[i], i == 0 ? 0 : attempts[0].Down + offset);
        }
    }

    void ObservePage(GpuiAttempt previous, GpuiAttempt next, long due)
    {
        var view = Await(previous.Outcome, due);
        if (view.Target(next.Target).Area != next.Control!.Area) throw new InvalidDataException();
        previous.Observed = view;
        previous.Checked = Now;
    }

    void Burst(List<GpuiAttempt> attempts, JsonElement intervals)
    {
        var source = Read();
        source.Expect(attempts[0].Source, size);
        var first = source.Target(attempts[0].Target);
        if (!first.Enabled || attempts[0].Search && !first.Focused) throw new InvalidDataException();
        var before = GpuiShot.Read(client);
        for (int i = 0; i < attempts.Count; i++)
        {
            var a = attempts[i];
            var single = singles[(a.Name, a.Metric == "scroll" ? i : 0)];
            a.Control = single.Control;
            a.X = single.X;
            a.Y = single.Y;
            a.Before = before;
            a.Reference = single.Reference;
            a.Hover = single.Hover;
            a.Held = single.Held;
            a.Unhovered = single.Unhovered;
        }
        if (first.Area != attempts[0].Control!.Area) throw new InvalidDataException();
        bool checkPages = Workbench && attempts.Any(a => a.Target == "back");
        Schedule(attempts, intervals, (a, due) => {
            if (!a.Search)
            {
                Until(due - Ms(5));
                a.Aim = Now;
                input.Move(a.X, a.Y);
                GpuiView.LiveHit(a.Control!, a.X, a.Y, Workbench);
                if (checkPages && due != 0 && Now >= due) throw new TimeoutException();
            }
            Until(due);
            a.Ready = Now;
            if (a.Ready > a.Began + Duration("readyMs")) throw new TimeoutException();
            Send(a, true);
        }, checkPages ? ObservePage : null);
        Verify(attempts[^1], source);
    }

    void ResetScroll(List<GpuiAttempt> attempts, List<long> setup, GpuiView origin)
    {
        var scroll = attempts[^1];
        foreach (var _ in attempts)
        {
            GpuiView.LiveHit(scroll.Control!, scroll.X, scroll.Y);
            setup.Add(input.Wheel(120));
        }
        long deadline = Now + Duration("readyMs");
        GpuiView top;
        do { top = Await("list-offset", deadline); }
        while (top.Anchor != origin.Anchor || top.FirstRow != origin.FirstRow);
        top.Expect("library", size);
    }

    internal static string[] Tiles(Box client, Pixels pixels)
    {
        const int columns = 4, rows = 4;
        int w = client.Width / columns, h = client.Height / rows;
        var hashes = new string[columns * rows];
        for (int i = 0; i < hashes.Length; i++)
        {
            var tile = new Box(client.X + i % columns * w, client.Y + i / columns * h, w, h);
            hashes[i] = Convert.ToHexStringLower(pixels.Hash(tile));
        }
        return hashes;
    }

    internal static void CheckClient(Box client, int width, int height, uint dpi)
    {
        if (dpi == 0 || client.Width != Math.Round(1200 * (double)dpi / 96) ||
            client.Height != Math.Round(800 * (double)dpi / 96) || client.X < 0 || client.Y < 0 ||
            client.X > width - client.Width || client.Y > height - client.Height)
            throw new InvalidDataException();
    }

    internal long Run(long deadline, object header, int width, int height, uint dpi)
    {
        bool wroteHeader = false;
        int index = 0;
        var attempts = new List<GpuiAttempt>();
        var setup = new List<long>();
        Action? interrupted = null;
        try
        {
            if (desktop == null) input.Arm(deadline, GpuiRelease.Plan.GetProperty("confirmMs").GetUInt32());
            while (!input.Active)
            {
                if (Now >= deadline) throw new TimeoutException();
                Thread.Yield();
            }
            client = input.Client();
            CheckClient(client, width, height, dpi);
            var frames = new GpuiFrames(client);
            desktop?.Observe(frames.Collect);
            Action<long, GpuiAttempt?>? pending = null;
            void Close(long until, GpuiAttempt? next = null)
            {
                if (pending == null) return;
                desktop!.Drain(until);
                pending(until, next);
                pending = null;
            }
            foreach (var group in GpuiRelease.Plan.GetProperty("sequences").EnumerateArray())
            {
                if (size == 0 && group.TryGetProperty("populated", out _)) continue;
                string mode = group.GetProperty("mode").GetString()!;
                bool burst = mode == "burst";
                var steps = group.GetProperty("steps").EnumerateArray().Select(e => e.GetString()!).ToArray();
                bool search = steps[0] == "a";
                // The local smoke test never types into a shared desktop or
                // treats UIA/GDI confirmation time as a presentation timestamp.
                if (desktop == null && (search || steps[0] == "scroll")) continue;
                attempts = [];
                setup = [];
                var current = attempts;
                var inputs = setup;
                var results = new List<object>();
                int groupIndex = index++;
                GpuiView? scrollOrigin = null;
                GpuiAttempt Attempt(string name)
                {
                    var a = new GpuiAttempt(name, Now, Workbench);
                    current.Add(a);
                    return a;
                }
                void Queue(int i)
                {
                    var a = current[i];
                    if (desktop == null)
                    {
                        Write(new { mode, attempt = a.Log(), readback = a.Checked, confirmed = a.Confirmed,
                            startup = a.Name == "startup" ? startupProbe : null,
                            heldChanged = burst || a.Hover.Length == 0 ? (bool?)null : !a.Hover.AsSpan().SequenceEqual(a.Held) });
                        a.Before = null;
                        return;
                    }
                    Close(a.Down, a);
                    if (i + 1 == steps.Length)
                        interrupted = () => {
                            if (index > groupIndex + 1)
                                Write(new { index = groupIndex, mode, client, setup = inputs,
                                    observations = current.Select(entry => entry.Log()), attempts = results, invalid = "interrupted" });
                        };
                    pending = (until, next) => {
                        results.Add(frames.Classify(a, i == 0 ? 0 : current[i-1].Down, queries, until, next));
                        a.Before = null;
                        if (i + 1 == steps.Length)
                        {
                            Write(new { index = groupIndex, mode, client, setup = inputs,
                                observations = current.Select(entry => entry.Log()), attempts = results });
                            interrupted = null;
                        }
                    };
                }
                if (search)
                {
                    Focus(setup);
                    Close(setup[0]);
                }
                if (burst)
                {
                    foreach (string name in steps) Attempt(name);
                    Burst(attempts, group.GetProperty("intervalsMs"));
                    for (int i = 0; i < attempts.Count; i++) Queue(i);
                }
                else for (int i = 0; i < steps.Length; i++)
                {
                    var a = Attempt(steps[i]);
                    bool startup = a.Name == "startup";
                    var source = startup ? Startup(Read, deadline, desktop == null) : Read();
                    if (!startup) source.Expect(a.Source, size);
                    if (i == 0 && a.Metric == "scroll") scrollOrigin = source;
                    Activate(a, source, startup ? deadline : a.Began + Duration("readyMs"));
                    Verify(a, source);
                    if (startup)
                    {
                        Write(header);
                        wroteHeader = true;
                    }
                    singles.Add((a.Name, a.Metric == "scroll" ? i : 0), a);
                    Queue(i);
                }
                if (groupIndex == 0)
                {
                    var first = attempts[0];
                    var next = attempts.Single(a => a.Name == "settings");
                    if (first.Control!.Area != next.Control!.Area || !GpuiFrames.Pressed(next.Hover, next.Held, first.Held))
                        throw new InvalidDataException();
                }
                if (search)
                {
                    if (!Read().Target("search-input").Focused) throw new InvalidDataException();
                    setup.Add(input.Clear());
                    Close(setup[^1]);
                    Await("library", Now + Duration("readyMs"));
                }
                if (scrollOrigin != null)
                {
                    ResetScroll(attempts, setup, scrollOrigin);
                    Close(setup[0]);
                }
            }
            long end = Now;
            desktop?.Finish();
            Close(end);
            return end;
        }
        catch (Exception error) when (error is not OutOfMemoryException)
        {
            if (!wroteHeader) Write(header);
            interrupted?.Invoke();
            Write(new { index = Math.Max(0, index - 1), client, setup, observations = attempts.Select(a => a.Log()),
                invalid = error is TimeoutException ? "timeout" : "observation",
                hresult = error.HResult.ToString("X8"),
                stage = new StackTrace(error, true).GetFrames()
                    .Where(f => f.GetMethod()?.DeclaringType?.Assembly == typeof(GpuiReplay).Assembly)
                    .Select(f => $"{f.GetMethod()!.DeclaringType!.Name}.{f.GetMethod()!.Name}:{f.GetFileLineNumber()}"),
                active = input.Active, timeout, startupProbe });
            throw;
        }
    }
}

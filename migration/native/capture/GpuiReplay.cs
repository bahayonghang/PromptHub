using System.Text.Json;

sealed class GpuiReplay(JsonElement plan, Desktop desktop, Input input, nint window, int size, StreamWriter output)
{
    readonly Dictionary<string, GpuiReference> queries = [];
    Box client;
    static long Now => Stopwatch.GetTimestamp();
    static long Ms(int value) => value * Stopwatch.Frequency / 1000;
    long Duration(string key) => Ms(plan.GetProperty(key).GetInt32());
    void Write(object row) => output.WriteLine(JsonSerializer.Serialize(row));
    static void Until(long at)
    {
        while (at - Now > Ms(20)) Thread.Sleep(1);
        while (Now < at) Thread.SpinWait(64);
    }

    GpuiView Read()
    {
        if (input.Client() != client) throw new InvalidDataException();
        return GpuiView.Read(window, input);
    }

    GpuiView Await(string state, long deadline)
    {
        while (Now < deadline)
        {
            var view = Read();
            if (view.State == "failure") throw new InvalidDataException();
            if (view.Matches(state, size))
            {
                view.Expect(state, size);
                return view;
            }
            Thread.Yield();
        }
        throw new TimeoutException();
    }

    GpuiView Startup(long deadline)
    {
        while (Now < deadline)
        {
            var view = Read();
            if (view.StartupEligible) return view;
            if (view.State == "failure") throw new InvalidDataException();
            Thread.Yield();
        }
        throw new TimeoutException();
    }

    void Activate(GpuiAttempt a, GpuiView view, long scheduled, long deadline)
    {
        var target = view.Target(a.Target);
        if (target.Enabled == a.Disabled || a.Search && !target.Focused) throw new InvalidDataException();
        a.Control = target;
        if (!a.Search) (a.X, a.Y) = GpuiView.Hit(target, input, true);
        a.Ready = Now;
        if (a.Name != "startup")
        {
            a.Before = GpuiShot.Read(client);
            if (a.Click) a.Hover = a.Before.Inspect(p => p.Hash(target.Area));
        }
        if (scheduled != 0) Until(scheduled);
        if (Now > deadline) throw new TimeoutException();
        if (a.Search)
        {
            a.Down = a.Dispatch = input.Key(char.ToUpperInvariant(a.Name[^1]));
            return;
        }
        if (a.Metric == "scroll")
        {
            a.Down = a.Dispatch = input.Wheel(-120);
            return;
        }
        if (a.Name != "startup") GpuiView.Hit(target, input, false);
        a.Down = input.Down();
        try
        {
            Until(a.Down + Ms(38));
            a.Held = Desktop.Snapshot(target.Area, (_, p) => p.Hash(target.Area));
            GpuiView.Hit(target, input, false);
            Until(a.Down + Duration("holdMs"));
        }
        finally { a.Dispatch = input.Up(); }
    }

    static bool Moved(GpuiView source, GpuiView destination) =>
        string.CompareOrdinal(destination.Anchor, source.Anchor) > 0 ||
        destination.Anchor == source.Anchor && destination.FirstRow.Y < source.FirstRow.Y;

    void Verify(GpuiAttempt a, GpuiView source, bool intermediate)
    {
        long deadline = a.Dispatch + Duration("timeoutMs");
        GpuiView view;
        if (intermediate)
        {
            // One fixed checkpoint, never an outcome-dependent wait between inputs.
            Until(a.Dispatch + Ms(a.Click ? 22 : 65));
            view = Read();
            view.Expect(a.Outcome, size);
        }
        else
        {
            do { view = Await(a.Outcome, deadline); }
            while (a.Metric == "scroll" && !Moved(source, view));
        }
        if (a.Metric == "scroll" && !Moved(source, view)) throw new InvalidDataException();
        a.Observed = view;
        var first = GpuiShot.Read(client);
        var reference = GpuiReference.From(first, view, a.Search);
        a.Checked = a.Confirmed = first.Tick;
        if (a.Disabled && !a.Before!.Inspect(reference.Matches)) throw new InvalidDataException();
        if (!intermediate)
        {
            Until(first.Tick + Duration("confirmMs"));
            var verify = Read();
            verify.Expect(a.Outcome, size);
            var last = GpuiShot.Read(client);
            if (verify.Region != view.Region || !last.Inspect(reference.Matches) ||
                a.Search && !last.Inspect(reference.Echo)) throw new InvalidDataException();
            a.Confirmed = last.Tick;
        }
        if (a.Search)
        {
            if (queries.TryGetValue(a.Name, out var prior) && (!first.Inspect(prior.Matches) || !first.Inspect(prior.Echo)))
                throw new InvalidDataException();
            queries[a.Name] = reference;
        }
        a.Reference = reference;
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

    // Replay committed a/ab/abc against independently calibrated single-key
    // pages. No UIA polling, screen read or file I/O between the burst keys.
    void QueryBurst(List<GpuiAttempt> attempts, JsonElement intervals)
    {
        var source = Await("library", Now + Duration("readyMs"));
        var field = source.Target("search-input");
        if (!field.Focused || !field.Enabled) throw new InvalidDataException();
        var before = GpuiShot.Read(client);
        for (int i = 0; i < attempts.Count; i++)
        {
            var a = attempts[i];
            a.Control = field;
            a.Before = before;
            a.Reference = queries[a.Name];
            if (i > 0)
            {
                var last = attempts[i-1];
                Until(last.Dispatch + Ms(intervals[i-1].GetInt32()));
                last.Checked = last.Confirmed = Now;
            }
            a.Ready = Now;
            a.Down = a.Dispatch = input.Key(char.ToUpperInvariant(a.Name[^1]));
        }
        Verify(attempts[^1], source, false);
    }

    internal void Run(long deadline, object header)
    {
        bool wroteHeader = false;
        int index = 0;
        var attempts = new List<GpuiAttempt>();
        var setup = new List<long>();
        try
        {
            while (!input.Active)
            {
                if (Now >= deadline) throw new TimeoutException();
                Thread.Yield();
            }
            client = input.Client();
            if (client is not { Width: 1200, Height: 800 } || client.X < 0 || client.Y < 0 ||
                client.X + client.Width > desktop.Width || client.Y + client.Height > desktop.Height)
                throw new InvalidDataException();
            foreach (var group in plan.GetProperty("sequences").EnumerateArray())
            {
                if (size == 0 && group.TryGetProperty("populated", out _)) continue;
                string mode = group.GetProperty("mode").GetString()!;
                bool burst = mode == "burst";
                var intervals = burst ? group.GetProperty("intervalsMs") : default;
                attempts.Clear();
                setup.Clear();
                var results = new List<object>();
                GpuiAttempt Attempt(string name)
                {
                    var c = plan.GetProperty("cases").GetProperty(name);
                    var a = new GpuiAttempt(name, c[0].GetString()!, c[1].GetString()!, c[2].GetString()!, c[3].GetString()!, Now);
                    attempts.Add(a);
                    return a;
                }
                var steps = group.GetProperty("steps").EnumerateArray().Select(e => e.GetString()!).ToArray();
                bool search = steps[0] == "a";
                if (search) Focus(setup);
                long previous = 0;
                var frames = new GpuiFrames(client);
                if (burst) desktop.Observe(frames.Collect);
                if (burst && search)
                {
                    foreach (string name in steps) Attempt(name);
                    QueryBurst(attempts, intervals);
                }
                else for (int i = 0; i < steps.Length; i++)
                {
                    var a = Attempt(steps[i]);
                    if (!burst)
                    {
                        frames = new(client);
                        desktop.Observe(frames.Collect);
                    }
                    bool startup = a.Name == "startup";
                    var source = startup ? Startup(deadline) : burst && i > 0 ? attempts[i-1].Observed! : Read();
                    if (!startup) source.Expect(a.Source, size);
                    long scheduled = burst && i > 0 ? attempts[i-1].Down + Ms(intervals[i-1].GetInt32()) : 0;
                    if (burst && i > 0) attempts[i-1].Confirmed = Now;
                    Activate(a, source, scheduled, startup ? deadline : a.Began + Duration("readyMs"));
                    Verify(a, source, burst && i + 1 < steps.Length);
                    if (!burst)
                    {
                        desktop.Finish();
                        if (startup)
                        {
                            // No hover wait before the first eligible down. Compare
                            // to the independently observed hover on the return.
                            Write(header);
                            wroteHeader = true;
                        }
                        results.Add(frames.Classify(a, previous, queries));
                        previous = a.Down;
                    }
                }
                if (burst)
                {
                    desktop.Finish();
                    foreach (var a in attempts)
                    {
                        results.Add(frames.Classify(a, previous, queries));
                        previous = a.Down;
                    }
                }
                if (index == 0)
                {
                    var first = attempts[0];
                    var next = attempts.Single(a => a.Name == "settings");
                    if (first.Control!.Area != next.Control!.Area || first.Held.AsSpan().SequenceEqual(next.Hover))
                        throw new InvalidDataException();
                }
                if (search)
                {
                    if (!Read().Target("search-input").Focused) throw new InvalidDataException();
                    setup.Add(input.Clear());
                    Await("library", Now + Duration("readyMs"));
                }
                Write(new { index, mode, client, setup, observations = attempts.Select(a => a.Log()), attempts = results });
                index++;
            }
        }
        catch (Exception error) when (error is not OutOfMemoryException)
        {
            if (!wroteHeader) Write(header);
            Write(new { index, client, setup, observations = attempts.Select(a => a.Log()),
                invalid = error is TimeoutException ? "timeout" : "observation" });
            throw;
        }
    }
}

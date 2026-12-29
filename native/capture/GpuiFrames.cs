// Capture only the current client, in memory. The source and two settled
// readbacks can veto a classification but can never supply a presentation tick.
sealed record GpuiShot(long Tick, Box Client, byte[] Data)
{
    internal static GpuiShot Read(Box client) => Desktop.Snapshot(client, (t, p) => new GpuiShot(t, client, p.Crop(client)));

    internal unsafe T Inspect<T>(Func<Pixels, T> read)
    {
        fixed (byte* ptr = Data)
            return read(new((nint)ptr, Client.Width * 4, Client.Width, Client.Height, Client.X, Client.Y));
    }
}

sealed record GpuiReference(Box Region, byte[] Body, Box Glyph, byte[] Text, Box Detail = default, byte[]? DetailHash = null)
{
    internal static GpuiReference From(GpuiShot shot, GpuiView view, bool search) => shot.Inspect(p =>
        new GpuiReference(view.Region, p.Hash(view.Region), search ? view.Glyph : default, search ? p.Crop(view.Glyph) : [],
            view.Detail, view.Detail == default ? null : p.Hash(view.Detail)));
    internal bool Matches(Pixels p) => MatchesBody(p, Body);
    internal bool MatchesBody(Pixels p, byte[] body) => body.AsSpan().SequenceEqual(p.Hash(Region)) &&
        (DetailHash == null || DetailHash.AsSpan().SequenceEqual(p.Hash(Detail)));
    internal bool Echo(Pixels p) => Text.Length != 0 && Pixels.SameGlyph(p.Crop(Glyph), Text, Glyph.Width);
}

sealed class GpuiAttempt
{
    internal readonly string Name, Target, Source, Outcome, Metric;
    internal readonly long Began;

    internal GpuiAttempt(string name, long began, bool workbench = false)
    {
        Began = began;
        // The fixed local clicks occupy the old plan slots, not its modal timings.
        if (workbench && name is "open" or "close")
        {
            (Name, Target, Source, Outcome) = name == "open"
                ? ("commands-open", "nav-commands", "library", "commands")
                : ("commands-back", "back", "commands", "library");
            Metric = "page";
            return;
        }
        Name = name;
        var step = GpuiRelease.Plan.GetProperty("cases").GetProperty(name);
        Target = step[0].GetString()!;
        Source = step[1].GetString()!;
        Outcome = step[2].GetString()!;
        Metric = step[3].GetString()!;
    }
    internal long Ready, Down, Activation, Aim;
    internal long? Checked, Confirmed;
    internal int X, Y;
    internal GpuiNode? Control;
    internal GpuiShot? Before;
    internal GpuiView? Observed;
    internal GpuiReference? Reference;
    internal byte[] Hover = [], Held = [];
    internal byte[]? Unhovered;
    internal bool Search => Metric == "search";
    internal bool Disabled => Metric == "disabled";
    internal bool Click => Metric is not ("search" or "scroll");

    internal void ExpectDisabled(GpuiView view, GpuiShot shot)
    {
        var button = view.Target(Target);
        if (button.Enabled || button.Area != Control?.Area || !shot.Inspect(p => Hover.AsSpan().SequenceEqual(p.Hash(button.Area))))
            throw new InvalidDataException();
    }

    internal object Log() => new { name = Name, began = Began, ready = Ready, down = Down, activation = Activation,
        target = Target, point = new[] { X, Y }, control = Control?.Area, source = Source, viewport = Observed?.Viewport,
        row = Observed?.FirstRow, anchor = Observed?.Anchor, state = Observed?.State };
}

sealed class GpuiFrames(Box client)
{
    readonly List<GpuiShot> pending = [];
    GpuiShot? preceding;
    long last;
    internal void Collect(long time, Pixels image)
    {
        lock (pending)
        {
            // May span two groups while waiting for the next real input.
            if (pending.Count >= 192 || time <= last) throw new InvalidDataException();
            pending.Add(new(time, client, image.Crop(client)));
            last = time;
        }
    }

    // The producer is drained through the exclusive boundary before this call.
    // Leave later presentations queued, including one exactly at the next down.
    List<GpuiShot> Take(long down, long until)
    {
        lock (pending)
        {
            int count = 0;
            while (count < pending.Count && pending[count].Tick < until) count++;
            int first = 0;
            while (first < count && pending[first].Tick < down) preceding = pending[first++];
            if (count - first > 96) throw new InvalidDataException();
            var shots = pending.GetRange(first, count - first);
            pending.RemoveRange(0, count);
            return shots;
        }
    }

    internal static bool Pressed(byte[] hover, byte[] held, byte[] actual) =>
        !hover.AsSpan().SequenceEqual(held) && actual.AsSpan().SequenceEqual(held);

    internal object Classify(GpuiAttempt a, long previous, IReadOnlyDictionary<string, GpuiReference> queries,
        long until, GpuiAttempt? next = null)
    {
        var reference = a.Reference ?? throw new InvalidDataException();
        var control = a.Control ?? throw new InvalidDataException();
        // A previously committed query may remain visible while the next
        // result is pending. Only a fresh publication of that old page is stale.
        var shots = Take(a.Down, until);
        var before = a.Before != null && preceding != null && preceding.Tick > a.Before.Tick ? preceding : a.Before;
        if (shots.Count > 0) preceding = shots[^1];
        if (before != null && !a.Disabled && (before.Inspect(reference.Matches) || before.Inspect(reference.Echo)))
            throw new InvalidDataException();
        // The next single's checked source supplies the switch at rest. Bursts
        // use that calibration, never learn a new acceptable state mid-flight.
        if (a.Target == "autosave" && a.Checked != null && next is { Target: "back", Before: not null })
            a.Unhovered = next.Before.Inspect(p => p.Hash(reference.Region));
        bool stale = false, result = false, echo = false;
        List<object[]> frames = [];
        var previousQueries = new HashSet<string>();
        if (a.Search && before != null)
            foreach (var (key, value) in queries)
                if (before.Inspect(value.Matches)) previousQueries.Add(key);
        foreach (var shot in shots)
        {
            shot.Inspect(p => {
                bool held = shot.Tick < a.Activation;
                bool press = false;
                if (a.Disabled)
                {
                    bool changed = !a.Hover.AsSpan().SequenceEqual(p.Hash(control.Area));
                    stale |= changed;
                    press = held && changed;
                }
                else if (held) press = Pressed(a.Hover, a.Held, p.Hash(control.Area));
                bool correct = reference.Matches(p);
                // Moving onto the next switch can change its hover wash before
                // down. Only its separately calibrated, same-value hover is valid.
                if (!correct && next is { Click: true } && next.Aim <= shot.Tick)
                {
                    if (next.Control?.Area == reference.Region)
                        correct = reference.MatchesBody(p, next.Hover);
                    else if (a.Unhovered != null)
                        correct = reference.MatchesBody(p, a.Unhovered);
                }
                if (held && correct && !a.Disabled) stale = true;
                if (a.Disabled)
                {
                    if (!correct) stale = true;
                    correct = false;
                }
                if (result && !correct) stale = true;
                result = correct;
                echo = reference.Echo(p);
                if (a.Search)
                {
                    foreach (var (key, value) in queries)
                    {
                        if (key == a.Name) continue;
                        if (!value.Matches(p)) previousQueries.Remove(key);
                        else if (!previousQueries.Contains(key) || correct) stale = true;
                    }
                }
                frames.Add([shot.Tick, press, correct, echo]);
                return true;
            });
        }
        if (a.Search && !echo) stale = true;
        return new { target = a.Target, ready = a.Ready, down = a.Down, activation = a.Activation,
            interval = previous == 0 ? 0 : a.Down - previous, enabled = control.Enabled,
            frames, @checked = a.Checked, confirmed = a.Confirmed, until, stale };
    }
}

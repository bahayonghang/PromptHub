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

sealed record GpuiReference(Box Region, byte[] Body, Box Glyph, byte[] Text)
{
    internal static GpuiReference From(GpuiShot shot, GpuiView view, bool search) => shot.Inspect(p =>
        new GpuiReference(view.Region, p.Hash(view.Region), search ? view.Glyph : default, search ? p.Crop(view.Glyph) : []));
    internal bool Matches(Pixels p) => Body.AsSpan().SequenceEqual(p.Hash(Region));
    internal bool Echo(Pixels p) => Text.Length != 0 && Pixels.SameGlyph(p.Crop(Glyph), Text, Glyph.Width);
}

sealed class GpuiAttempt(string name, string target, string source, string outcome, string metric, long began)
{
    internal readonly string Name = name, Target = target, Source = source, Outcome = outcome, Metric = metric;
    internal readonly long Began = began;
    internal long Ready, Down, Dispatch, Checked, Confirmed;
    internal int X, Y;
    internal GpuiNode? Control;
    internal GpuiShot? Before;
    internal GpuiView? Observed;
    internal GpuiReference? Reference;
    internal byte[] Hover = [], Held = [];
    internal bool Search => Metric == "search";
    internal bool Disabled => Metric == "disabled";
    internal bool Click => Metric is not ("search" or "scroll");
    internal object Log() => new { name = Name, began = Began, ready = Ready, down = Down, dispatch = Dispatch,
        target = Target, point = new[] { X, Y }, control = Control?.Area, source = Source, viewport = Observed?.Viewport,
        row = Observed?.FirstRow, anchor = Observed?.Anchor, state = Observed?.State };
}

sealed class GpuiFrames(Box client)
{
    readonly List<GpuiShot> shots = [];
    internal void Collect(long time, Pixels image)
    {
        if (shots.Count >= 96 || shots.Count > 0 && shots[^1].Tick >= time) throw new InvalidDataException();
        shots.Add(new(time, client, image.Crop(client)));
    }

    internal static bool Pressed(byte[] hover, byte[] held, byte[] actual) =>
        !hover.AsSpan().SequenceEqual(held) && actual.AsSpan().SequenceEqual(held);

    internal object Classify(GpuiAttempt a, long previous, IReadOnlyDictionary<string, GpuiReference> queries)
    {
        var reference = a.Reference ?? throw new InvalidDataException();
        var control = a.Control ?? throw new InvalidDataException();
        // A previously committed query may remain visible while the next
        // result is pending. Only a fresh publication of that old page is stale.
        var before = a.Search ? shots.LastOrDefault(s => s.Tick < a.Down && s.Tick > a.Before!.Tick) ?? a.Before : a.Before;
        if (before != null && !a.Disabled && (before.Inspect(reference.Matches) || before.Inspect(reference.Echo)))
            throw new InvalidDataException();
        bool stale = false, result = false, echo = false;
        int effects = 0;
        List<object[]> frames = [];
        var previousQueries = new HashSet<string>();
        if (a.Search && before != null)
            foreach (var (key, value) in queries)
                if (before.Inspect(value.Matches)) previousQueries.Add(key);
        foreach (var shot in shots)
        {
            if (shot.Tick < a.Down || shot.Tick > a.Confirmed) continue;
            shot.Inspect(p => {
                bool held = shot.Tick < a.Dispatch;
                bool press = held && !a.Disabled && Pressed(a.Hover, a.Held, p.Hash(control.Area));
                bool correct = reference.Matches(p);
                if (held && correct && !a.Disabled) stale = true;
                if (a.Disabled)
                {
                    if (!correct) stale = true;
                    correct = false;
                }
                if (correct && !result) effects++;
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
        return new { target = a.Target, ready = a.Ready, down = a.Down, dispatch = a.Dispatch,
            interval = previous == 0 ? 0 : a.Down - previous, enabled = control.Enabled,
            effects = Enumerable.Repeat(a.Outcome, effects).ToArray(), frames, @checked = a.Checked, confirmed = a.Confirmed, stale };
    }
}

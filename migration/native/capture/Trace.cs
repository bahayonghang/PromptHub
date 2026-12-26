using System.Text.Json;

// The same QPC clock backs Stopwatch and DXGI_OUTDUPL_FRAME_INFO.LastPresentTime.
// UIA attributes the terminal image. Its potentially slow read is never the timer.
sealed class Trace(Desktop desktop, StreamWriter output)
{
    record Frame(long Time, byte[] Body, byte[] Count, byte[]? Text);
    readonly List<Frame> frames = new();
    readonly List<(long stamp, byte[] pixels)> cold = new();
    readonly Box center = new(desktop.Width / 2 - 640, desktop.Height / 2 - 450, 1280, 900);
    byte[]? initialCount;

    internal void BeginCold() => desktop.Observe((stamp, pixels) =>
    {
        // The eventual UIA viewport isn't known at process creation. Retain only
        // the center in RAM, with a hard cap; never evict an earlier frame.
        if (cold.Count >= 100) throw new InvalidDataException();
        cold.Add((stamp, pixels.Crop(center)));
    });

    void Add(long stamp, Pixels pixels, Box body, Box? glyph)
    {
        var footer = new Box(body.X, body.Y + body.Height - 28, 150, 24);
        frames.Add(new(stamp, pixels.Hash(body), pixels.Hash(footer), glyph is Box strip ? pixels.Crop(strip) : null));
    }

    internal unsafe void FinishCold(long start, Library page, JsonElement action, Func<object> minimum)
    {
        desktop.Observe(null);
        long end = Stopwatch.GetTimestamp();
        var box = page.Body with { X = page.Body.X - center.X, Y = page.Body.Y - center.Y };
        foreach (var (stamp, data) in cold)
        {
            fixed (byte* ptr = data) Add(stamp, new((nint)ptr, center.Width * 4, center.Width, center.Height), box, null);
        }
        cold.Clear();
        page.Result.Expect(action);
        var images = Classify(start, end, 0);
        output.WriteLine(JsonSerializer.Serialize(new {
            @case = "startup", actionId = action.GetProperty("id").GetString(), run = 0, index = 1,
            before = (Page?)null, after = page.Result, input = start, end, valid = true, dropped = 0,
            frames = images, windows = new[] { page.Window(), minimum() }
        }));
    }

    object[][] Classify(long start, long end, int glyphWidth)
    {
        var target = frames.Last();
        var rows = new List<object[]>();
        bool matched = false, echoed = false;
        long first = 0;
        foreach (var frame in frames)
        {
            if (frame.Time <= start) continue;
            bool page = frame.Body.AsSpan().SequenceEqual(target.Body);
            bool glyph = glyphWidth != 0 && Pixels.SameGlyph(frame.Text!, target.Text!, glyphWidth);
            if ((matched && !page) || (echoed && !glyph) || (page && !glyph && glyphWidth != 0))
                throw new InvalidDataException();
            if (initialCount != null && !frame.Count.AsSpan().SequenceEqual(initialCount) && !page)
                throw new InvalidDataException(); // a different count accompanied the wrong body
            if (page && !matched) first = frame.Time;
            matched |= page;
            echoed |= glyph;
            rows.Add([frame.Time, page, glyph]);
        }
        if (!matched || end - first < Stopwatch.Frequency / 4) throw new InvalidDataException();
        initialCount ??= target.Count;
        frames.Clear();
        return rows.ToArray();
    }

    internal Library Action(string name, JsonElement action, int run, int index, Library source,
        Func<long> activate, Func<Library> read, bool search)
    {
        desktop.Observe((stamp, pixels) => Add(stamp, pixels, source.Body, search ? source.Glyph : null));
        long start = activate();
        Thread.Sleep(850);
        var target = read();
        target.Result.Expect(action);
        target.CheckAnchor();
        if (target.Body != source.Body || target.Glyph != source.Glyph) throw new InvalidDataException();
        desktop.Observe(null);
        long end = Stopwatch.GetTimestamp();
        var images = Classify(start, end, search ? source.Glyph.Width : 0);
        output.WriteLine(JsonSerializer.Serialize(new {
            @case = name, actionId = action.GetProperty("id").GetString(), run, index,
            before = source.Result, after = target.Result, input = start, end, valid = true, dropped = 0,
            frames = images
        }));
        return target;
    }

    internal void Scroll(Input input, Library source, JsonElement action, int run, int index, Func<Library> read)
    {
        source.Center();
        var (offset, range) = source.Geometry();
        var stripe = new Box(source.Body.X + 35, source.Body.Y + 75, 550, 390);
        var motion = new List<long[]>();
        var wheels = new List<long[]>();
        uint[]? prior = null;
        long duration = (run == 0 ? 1 : 10) * Stopwatch.Frequency;
        long start = 0, completed = 0;
        desktop.Observe((time, image) =>
        {
            long first = Volatile.Read(ref start);
            if (first == 0 || time <= first || completed != 0) return;
            var lines = image.Stripe(stripe);
            int change = prior == null ? 0 : Pixels.Motion(prior, lines);
            prior = lines;
            // Stationary desktop refreshes are not movement. The full gap to
            // the next translated frame is retained and scored (or rejected).
            if (change == 0) return;
            int position = Interlocked.Add(ref offset, change);
            if (position * 5 < range || position * 5 > 4 * range) throw new InvalidDataException();
            motion.Add([time, position]);
            if (time - motion[0][0] >= duration) Volatile.Write(ref completed, time);
        });
        long reverse = 0;
        int direction = 1;
        while (Volatile.Read(ref completed) == 0)
        {
            long now = Stopwatch.GetTimestamp();
            int position = Volatile.Read(ref offset);
            if (start != 0 && now - start > duration + Stopwatch.Frequency / 2) throw new InvalidDataException();
            if (now >= reverse || direction == 1 && position * 3 > range * 2 || direction == -1 && position * 3 < range)
            {
                if (reverse != 0) direction = -direction;
                reverse = now + Stopwatch.Frequency / 2;
            }
            long stamp = input.Wheel(-direction * 6);
            if (start == 0) Volatile.Write(ref start, stamp);
            wheels.Add([stamp, direction]);
            Thread.Sleep(9);
        }
        desktop.Observe(null);
        long end = Stopwatch.GetTimestamp();
        var target = read();
        target.Result.Expect(action);
        var measured = target.Geometry();
        if (measured.range != range || Math.Abs(measured.offset - offset) > 64) throw new InvalidDataException();
        output.WriteLine(JsonSerializer.Serialize(new {
            @case = "scroll", actionId = action.GetProperty("id").GetString(), run, index,
            before = source.Result, after = target.Result, input = start, end, valid = true, dropped = 0,
            range, frames = motion, inputs = wheels
        }));
    }
}

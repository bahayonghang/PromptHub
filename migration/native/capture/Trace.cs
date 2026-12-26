using System.Text.Json;

// The same QPC clock backs Stopwatch and DXGI_OUTDUPL_FRAME_INFO.LastPresentTime.
// UIA and synchronized desktop readbacks can reject a sample, never time it.
sealed class Trace(Desktop desktop, StreamWriter output)
{
    internal record Frame(long Time, byte[] Body, byte[] Count, byte[]? Text);
    internal record Proof(long Uia, Frame First, Frame Last);
    readonly List<Frame> frames = new();
    readonly List<(long stamp, byte[] pixels)> cold = new();
    readonly Box center = new(desktop.Width / 2 - 640, desktop.Height / 2 - 450, 1280, 900);

    void Write(string name, JsonElement action, int run, int index, Page? before, Page after,
        long start, long end, object images, Proof? proof = null, object[]? windows = null,
        int? range = null, List<long[]>? inputs = null)
    {
        var row = new Dictionary<string, object?> {
            ["case"] = name, ["actionId"] = action.GetProperty("id").GetString(), ["run"] = run, ["index"] = index,
            ["before"] = before, ["after"] = after, ["input"] = start, ["end"] = end, ["valid"] = true,
            ["dropped"] = 0, ["frames"] = images
        };
        if (proof != null) row["proof"] = new[] { proof.Uia, proof.First.Time, proof.Last.Time };
        if (windows != null) row["windows"] = windows;
        if (range != null) row["range"] = range;
        if (inputs != null) row["inputs"] = inputs;
        output.WriteLine(JsonSerializer.Serialize(row));
    }

    internal void BeginCold()
    {
        // Keep the pre-launch image separate from all DXGI presentations.
        cold.Add(Desktop.Snapshot(center, (stamp, pixels) => (stamp, pixels.Crop(center))));
        desktop.Observe((stamp, pixels) =>
        {
            if (cold.Count > 100) throw new InvalidDataException();
            cold.Add((stamp, pixels.Crop(center)));
        });
    }

    static Frame Inspect(long stamp, Pixels pixels, Box body, Box? glyph)
    {
        var footer = new Box(body.X, body.Y + body.Height - 28, 150, 24);
        return new(stamp, pixels.Hash(body), pixels.Hash(footer), glyph is Box strip ? pixels.Crop(strip) : null);
    }

    static Frame Snapshot(Box body, Box? glyph)
    {
        int top = glyph?.Y ?? body.Y;
        var area = new Box(body.X, top, body.Width, body.Y + body.Height - top);
        return Desktop.Snapshot(area, (time, pixels) => Inspect(time, pixels, body, glyph));
    }

    Proof Verify(Library page, JsonElement action, Func<Library> read, Box? glyph, LayoutProof? layout = null)
    {
        page.Result.Expect(action);
        page.CheckAnchor();
        long uia = Stopwatch.GetTimestamp();
        var first = Snapshot(page.Body, glyph);
        if (layout != null)
        {
            var titles = page.FirstTitles();
            if (!Desktop.Snapshot(page.Body, (_, pixels) =>
                pixels.Hash(page.Body).AsSpan().SequenceEqual(first.Body) && layout.Moved(pixels, titles)))
                throw new InvalidDataException();
        }
        Thread.Sleep(250);
        var check = read();
        check.Result.Expect(action);
        check.CheckAnchor();
        if (check.Body != page.Body || check.Glyph != page.Glyph) throw new InvalidDataException();
        var last = Snapshot(page.Body, glyph);
        desktop.Finish();
        return new(uia, first, last);
    }

    internal unsafe void FinishCold(long start, Library page, JsonElement action, Func<Library> read, Func<object> minimum)
    {
        var proof = Verify(page, action, read, null);
        long end = Stopwatch.GetTimestamp();
        Frame Decode((long stamp, byte[] data) item)
        {
            fixed (byte* ptr = item.data)
                return Inspect(item.stamp, new((nint)ptr, center.Width * 4, center.Width, center.Height,
                    center.X, center.Y), page.Body, null);
        }
        var baseline = Decode(cold[0]);
        for (int i = 1; i < cold.Count; i++) frames.Add(Decode(cold[i]));
        cold.Clear();
        var images = Classify(frames, start, end, 0, baseline, proof, null);
        frames.Clear();
        Write("startup", action, 0, 1, null, page.Result, start, end, images, proof, [page.Window(), minimum()]);
    }

    internal static List<object[]> Classify(List<Frame> frames, long start, long end, int glyphWidth,
        Frame baseline, Proof proof, bool? countChanged)
    {
        var target = proof.First;
        bool Page(Frame f) => f.Body.AsSpan().SequenceEqual(target.Body);
        bool Glyph(Frame f) => glyphWidth != 0 && Pixels.SameGlyph(f.Text!, target.Text!, glyphWidth);
        bool OldCount(Frame f) => f.Count.AsSpan().SequenceEqual(baseline.Count);
        if (baseline.Time >= start || proof.Uia <= start || target.Time <= proof.Uia || proof.Last.Time > end ||
            4 * (proof.Last.Time - target.Time) < Stopwatch.Frequency ||
            Page(baseline) || Glyph(baseline) || !Page(proof.Last) || glyphWidth != 0 && !Glyph(proof.Last) ||
            countChanged == OldCount(target)) throw new InvalidDataException();

        var rows = new List<object[]>(frames.Count);
        bool matched = false, echoed = false;
        long previous = 0;
        foreach (var frame in frames)
        {
            if (frame.Time <= previous || frame.Time > end) throw new InvalidDataException();
            previous = frame.Time;
            bool page = Page(frame), glyph = Glyph(frame);
            if (frame.Time <= start)
            {
                if (page || glyph) throw new InvalidDataException();
                continue;
            }
            if (matched && !page || echoed && !glyph || page && !glyph && glyphWidth != 0 ||
                !matched && frame.Time > target.Time) throw new InvalidDataException();
            if (countChanged != null && !OldCount(frame) && !page)
                throw new InvalidDataException(); // a different count accompanied the wrong body
            matched |= page;
            echoed |= glyph;
            rows.Add([frame.Time, page, glyph]);
        }
        if (!matched) throw new InvalidDataException();
        return rows;
    }

    internal Library Action(string name, JsonElement action, int run, int index, Library source,
        Func<long> activate, Func<Library> read, bool search)
    {
        Box? glyph = search ? source.Glyph : null;
        LayoutProof? layout = null;
        if (name is "grid-list" or "list-grid")
        {
            var titles = source.FirstTitles();
            layout = Desktop.Snapshot(source.Body, (_, pixels) => new LayoutProof(pixels, titles));
        }
        var baseline = Snapshot(source.Body, glyph);
        desktop.Observe((stamp, pixels) => frames.Add(Inspect(stamp, pixels, source.Body, glyph)));
        long start = activate();
        Thread.Sleep(850);
        var target = read();
        if (target.Body != source.Body || target.Glyph != source.Glyph) throw new InvalidDataException();
        var proof = Verify(target, action, read, glyph, layout);
        long end = Stopwatch.GetTimestamp();
        var images = Classify(frames, start, end, glyph?.Width ?? 0, baseline, proof,
            source.Result.total != target.Result.total);
        frames.Clear();
        Write(name, action, run, index, source.Result, target.Result, start, end, images, proof);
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
        desktop.Finish();
        long end = Stopwatch.GetTimestamp();
        var target = read();
        target.Result.Expect(action);
        var measured = target.Geometry();
        if (measured.range != range || Math.Abs(measured.offset - offset) > 64) throw new InvalidDataException();
        Write("scroll", action, run, index, source.Result, target.Result, start, end, motion,
            range: range, inputs: wheels);
    }
}

using System.Text.Json;

// The same QPC clock backs Stopwatch and DXGI_OUTDUPL_FRAME_INFO.LastPresentTime.
// UIA and synchronized desktop readbacks can reject a sample, never time it.
sealed class Trace(Desktop desktop, StreamWriter output)
{
    internal record Frame(long Time, byte[] Body, byte[] Count, byte[]? Text, bool BlankPanel = false);
    internal record Proof(long Uia, Frame First, Frame Last);
    readonly List<Frame> frames = new();
    byte[]? emptyCaption;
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

    static Frame Inspect(long stamp, Pixels pixels, Library page, Box? glyph) =>
        new(stamp, pixels.Hash(page.Body), pixels.Hash(page.Count), glyph is Box strip ? pixels.Crop(strip) : null,
            page is NativeLibrary && pixels.Flat(page.Body));

    static Frame Snapshot(Library page, Box? glyph)
    {
        var body = page.Body;
        int top = glyph?.Y ?? body.Y, bottom = Math.Max(body.Y + body.Height, page.Count.Y + page.Count.Height);
        var area = new Box(body.X, top, body.Width, bottom - top);
        return Desktop.Snapshot(area, (time, pixels) => Inspect(time, pixels, page, glyph));
    }

    Proof Verify(Library page, JsonElement action, Func<Library> read, Box? glyph, LayoutProof? layout = null)
    {
        page.ExpectViewport(action);
        long uia = Stopwatch.GetTimestamp();
        var first = Snapshot(page, glyph);
        if (layout != null)
        {
            var titles = page.FirstTitles();
            if (!Desktop.Snapshot(page.Body, (_, pixels) =>
                pixels.Hash(page.Body).AsSpan().SequenceEqual(first.Body) && layout.Moved(pixels, titles)))
                throw new InvalidDataException();
        }
        Thread.Sleep(250);
        var check = read();
        check.ExpectViewport(action);
        if (check.Body != page.Body || check.Glyph != page.Glyph || check.Count != page.Count ||
            !check.Result.pageIds.SequenceEqual(page.Result.pageIds)) throw new InvalidDataException();
        var last = Snapshot(page, glyph);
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
                    center.X, center.Y), page, null);
        }
        var baseline = Decode(cold[0]);
        for (int i = 1; i < cold.Count; i++) frames.Add(Decode(cold[i]));
        cold.Clear();
        var images = Classify(frames, start, end, 0, baseline, proof, null, page is NativeLibrary);
        frames.Clear();
        var window = page.Window();
        var after = page.Complete(action);
        Write("startup", action, 0, 1, null, after, start, end, images, proof, [window, minimum()]);
    }

    internal static List<object[]> Classify(List<Frame> frames, long start, long end, int glyphWidth,
        Frame baseline, Proof proof, bool? countChanged, bool native = false, byte[]? emptyCaption = null)
    {
        var target = proof.First;
        bool Page(Frame f) => f.Body.AsSpan().SequenceEqual(target.Body) &&
            (!native || f.Count.AsSpan().SequenceEqual(target.Count));
        bool Glyph(Frame f) => glyphWidth != 0 && Pixels.SameGlyph(f.Text!, target.Text!, glyphWidth);
        bool OldCount(Frame f) => f.Count.AsSpan().SequenceEqual(baseline.Count);
        if (baseline.Time >= start || proof.Uia <= start || target.Time <= proof.Uia || proof.Last.Time > end ||
            4 * (proof.Last.Time - target.Time) < Stopwatch.Frequency ||
            Page(baseline) || Glyph(baseline) || !Page(proof.Last) || glyphWidth != 0 && !Glyph(proof.Last) ||
            countChanged == OldCount(target)) throw new InvalidDataException();

        var rows = new List<object[]>(frames.Count);
        bool matched = false, echoed = false;
        long previous = 0;
        byte[]? loading = null;
        foreach (var frame in frames)
        {
            if (frame.Time <= previous || frame.Time > end) throw new InvalidDataException();
            previous = frame.Time;
            bool page = Page(frame), glyph = Glyph(frame);
            if (frame.Time <= start)
            {
                // The IME window may cover part of the list before Space.
                // Never accept an already present endpoint on either clock.
                if (page || glyph) throw new InvalidDataException();
                continue;
            }
            if (native && countChanged != null && !page &&
                (!OldCount(frame) || !frame.Body.AsSpan().SequenceEqual(baseline.Body)))
            {
                // NSH removes the entire list during a query and displays one
                // loading caption. A third result (even at equal count), mixed
                // old/new content or a second intermediate caption is invalid.
                if (countChanged != true || !frame.BlankPanel || OldCount(frame) ||
                    frame.Count.AsSpan().SequenceEqual(target.Count) || frame.Count.AsSpan().SequenceEqual(emptyCaption) ||
                    loading != null && !loading.AsSpan().SequenceEqual(frame.Count))
                    throw new InvalidDataException();
                loading = frame.Count;
            }
            if (matched && !page || echoed && !glyph || page && !glyph && glyphWidth != 0 ||
                !matched && frame.Time > target.Time) throw new InvalidDataException();
            if (!native && countChanged != null && !OldCount(frame) && !page)
                throw new InvalidDataException(); // a different count accompanied the wrong body
            matched |= page;
            echoed |= glyph;
            rows.Add([frame.Time, page, glyph]);
        }
        if (!matched) throw new InvalidDataException();
        return rows;
    }

    internal Library Action(string name, JsonElement action, int run, int index, Library source, Page before,
        Func<long> activate, Func<Library> read, bool search)
    {
        Box? glyph = search ? source.Glyph : null;
        LayoutProof? layout = null;
        if (name is "grid-list" or "list-grid")
        {
            var titles = source.FirstTitles();
            layout = Desktop.Snapshot(source.Body, (_, pixels) => new LayoutProof(pixels, titles));
        }
        var baseline = Snapshot(source, glyph);
        desktop.Observe((stamp, pixels) => frames.Add(Inspect(stamp, pixels, source, glyph)));
        long start = activate();
        Thread.Sleep(850);
        var target = read();
        if (target.Body != source.Body || target.Glyph != source.Glyph || target.Count != source.Count)
            throw new InvalidDataException();
        var proof = Verify(target, action, read, glyph, layout);
        long end = Stopwatch.GetTimestamp();
        var images = Classify(frames, start, end, glyph?.Width ?? 0, baseline, proof,
            before.total != target.Result.total, source is NativeLibrary, emptyCaption);
        frames.Clear();
        var after = target.Complete(action);
        // The pinned first warmup is the real zero-result query. Its empty
        // panel must not masquerade as a loading state in subsequent queries.
        if (source is NativeLibrary && after.total == 0)
        {
            if (emptyCaption != null && !proof.First.Count.AsSpan().SequenceEqual(emptyCaption))
                throw new InvalidDataException();
            emptyCaption = proof.First.Count;
        }
        Write(name, action, run, index, before, after, start, end, images, proof);
        return target;
    }

    internal void Scroll(Input input, Library source, JsonElement action, int run, int index, Func<Library> read)
    {
        var before = source.Complete(action);
        source.Center(before);
        var (offset, range) = (source is NativeLibrary ? read() : source).Geometry(before);
        var stripe = new Box(source.Body.X + 35, source.Body.Y + 75, 550, 390);
        var motion = new List<long[]>();
        var wheels = new List<long[]>();
        bool native = source is NativeLibrary;
        uint[]? prior = native ? Desktop.Snapshot(stripe, (_, pixels) => pixels.Stripe(stripe, native)) : null;
        long duration = (run == 0 ? 1 : 10) * Stopwatch.Frequency;
        long start = 0, completed = 0;
        desktop.Observe((time, image) =>
        {
            long first = Volatile.Read(ref start);
            if (first == 0 || time <= first || completed != 0) return;
            var lines = image.Stripe(stripe, native);
            int change = prior == null ? 0 : Pixels.Motion(prior, lines);
            prior = lines;
            // Stationary desktop refreshes are not movement. The full gap to
            // the next translated frame is retained and scored (or rejected).
            if (change == 0) return;
            if (native && motion.Count == 0 && change < 0) throw new InvalidDataException();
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
        var measured = target.Geometry(before);
        if (measured.range != range || Math.Abs(measured.offset - offset) > 64) throw new InvalidDataException();
        Page after;
        if (target is NativeLibrary)
        {
            ValidateMotion(motion, wheels, start, end, duration);
            target.Top();
            after = read().Complete(action);
        }
        else
        {
            target.Result.Expect(action);
            after = target.Result;
            source.Top();
        }
        Write("scroll", action, run, index, before, after, start, end, motion,
            range: range, inputs: wheels);
    }

    internal static void ValidateMotion(List<long[]> frames, List<long[]> inputs, long start, long end, long duration)
    {
        long gap = Stopwatch.Frequency / 10;
        if (inputs.Count == 0 || frames.Count < 2 || inputs[0][0] != start || inputs[^1][0] > end ||
            frames[0][0] <= start || frames[0][0] - start > gap || frames[^1][0] > end ||
            frames[^1][0] - frames[0][0] < duration || frames[^1][0] - frames[0][0] > duration + gap ||
            frames[^1][0] - inputs[^1][0] > gap || inputs[^1][0] - frames[^1][0] > Stopwatch.Frequency / 50)
            throw new InvalidDataException();
        int command = 0, signs = 0;
        long up = -Stopwatch.Frequency, down = up;
        for (int i = 0; i < frames.Count; i++)
        {
            var frame = frames[i];
            while (command < inputs.Count && inputs[command][0] <= frame[0])
            {
                var input = inputs[command++];
                if (command > 1 && input[0] - inputs[command - 2][0] > gap) throw new InvalidDataException();
                if (input[1] > 0) down = input[0]; else up = input[0];
            }
            if (i == 0) continue;
            long elapsed = frame[0] - frames[i - 1][0], delta = frame[1] - frames[i - 1][1];
            if (elapsed <= 0 || elapsed > gap || delta == 0 || Math.Abs(delta) > 64 ||
                frame[0] - (delta > 0 ? down : up) > gap * 2) throw new InvalidDataException();
            signs |= delta > 0 ? 1 : 2;
        }
        if (signs != 3) throw new InvalidDataException();
    }
}

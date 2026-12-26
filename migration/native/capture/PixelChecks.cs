// No display, library, capture API or input is accessed by this command.
static class PixelChecks
{
    static unsafe bool TitleMovement()
    {
        // A changed hover background or single title is not a page layout switch.
        var pixels = Enumerable.Repeat(0xffffffffu, 160 * 80).ToArray();
        Box[] list = [new(4, 4, 52, 18), new(4, 48, 52, 18)];
        Box[] grid = [new(10, 24, 52, 18), new(92, 24, 52, 18)];
        void Ink(Box area)
        {
            for (int y = 3; y < 15; y++)
                for (int x = 2; x < 50; x += 5) pixels[(area.Y + y) * 160 + area.X + x] = 0xff303030;
        }
        foreach (var box in list) Ink(box);
        fixed (uint* ptr = pixels)
        {
            var image = new Pixels((nint)ptr, 160 * 4, 160, 80);
            var source = new LayoutProof(image, list);
            Array.Fill(pixels, 0xffb0b0b0u, 0, 160);
            if (source.Moved(image, grid)) return false;
            foreach (var box in grid) Ink(box);
            if (source.Moved(image, grid)) return false;
            Array.Fill(pixels, 0xffffffffu);
            foreach (var box in grid) Ink(box);
            if (!source.Moved(image, grid)) return false;
            var back = new LayoutProof(image, grid);
            Array.Fill(pixels, 0xffffffffu);
            foreach (var box in list) Ink(box);
            return back.Moved(image, list);
        }
    }

    static bool Invalid(Action act)
    {
        try { act(); }
        catch (InvalidDataException) { return true; }
        return false;
    }

    static bool NativePages()
    {
        if (NativeLibrary.Total("1 to 50 of 10000") != 10000 ||
            NativeLibrary.Total("No prompts found · 0") != 0 ||
            !Invalid(() => NativeLibrary.Total("1 to 49 of 10000")) ||
            !Invalid(() => NativeLibrary.Total("51 to 100 of 10000")) ||
            !Invalid(() => NativeLibrary.Total("Loading prompts…"))) return false;
        var ids = new List<string> { "PH00001", "PH00002", "PH00003" };
        var tail = new Page(["PH00002", "PH00003", "PH00004"], 4, "PH00002", "grid");
        if (!Invalid(() => NativeLibrary.Append(ids, tail with { pageIds = ["PH00004"] }, 4, "grid")) ||
            !Invalid(() => NativeLibrary.Append(ids, tail with { pageIds = ["PH00002", "PH00004"] }, 4, "grid")) ||
            !Invalid(() => NativeLibrary.Append(ids, tail with { pageIds = ["PH00002", "PH00009", "PH00004"] }, 4, "grid")) ||
            !Invalid(() => NativeLibrary.Append(ids, tail, 4, "list")) ||
            !Invalid(() => NativeLibrary.Append(ids, tail, 5, "grid"))) return false;
        NativeLibrary.Append(ids, tail, 4, "grid");
        if (!ids.SequenceEqual(["PH00001", "PH00002", "PH00003", "PH00004"])) return false;
        if (NativeRelease.Version("desktop:1.0.0", "desktop:") != NativeRelease.Version("helper:1.0.0", "helper:") ||
            !Invalid(() => NativeRelease.Version("desktop:1.0.0", "helper:")) ||
            !Invalid(() => NativeRelease.Version("helper:1.0.0\0", "helper:"))) return false;
        return true;
    }

    static bool Idle()
    {
        long start = Stopwatch.Frequency, end = start * 61;
        var counter = new PresentCounter();
        void Pair(long t, uint status = 0)
        {
            counter.Observe(7, t, 42, 0, 1, 9, 24, 0);
            counter.Observe(7, t + 1, 43, 0, 2, 9, 4, status);
        }
        Pair(start - 8);
        if (!Invalid(() => counter.Count(start, end, false))) return false;
        Pair(end + 8);
        if (counter.Count(start, end, false) != 0 || !Invalid(() => counter.Count(start, end, true)) ||
            !Invalid(() => counter.Count(start, end - 1, false))) return false;
        Pair(start + 1000);
        counter.Observe(8, end - 70, 55, 0, 1, 14, 24, 0);
        counter.Observe(8, end - 60, 56, 0, 2, 14, 4, 0);
        if (counter.Count(start, end, false) != 2) return false;
        counter.Observe(8, end - 10, 42, 0, 1, 9, 24, 0);
        if (!Invalid(() => counter.Count(start, end, false))) return false;
        counter.Observe(8, end - 9, 43, 0, 2, 9, 4, 0);
        var incomplete = counter;
        incomplete.Observe(8, end - 8, 42, 0, 1, 9, 16, 0); // truncated at SyncInterval
        incomplete.Observe(8, end - 7, 43, 0, 2, 9, 4, 0);
        if (!Invalid(() => incomplete.Count(start, end, false))) return false;
        counter = new PresentCounter();
        Pair(start - 10);
        Pair(end - 5, 1);
        Pair(end + 10);
        return Invalid(() => counter.Count(start, end, false));
    }

    static bool Directions()
    {
        long step = Stopwatch.Frequency / 20;
        List<long[]> inputs = [], frames = [];
        for (int i = 0; i <= 20; i++)
        {
            inputs.Add([1 + step * i, i <= 10 ? 1 : -1]);
            frames.Add([2 + step * i, 100 + (i <= 10 ? i : 20 - i)]);
        }
        void Check() => Trace.ValidateMotion(frames, inputs, 1, 2 + step * 20, step * 20);
        Check();
        frames[3][1] = 101; // reversed before any wheel-up dispatch
        return Invalid(Check);
    }

    internal static int Run()
    {
        if (!TitleMovement()) return 8;
        if (!NativePages()) return 12;
        if (!Idle()) return 13;
        if (!Directions()) return 14;
        byte[] text = new byte[40 * 20 * 4];
        byte[] blink = (byte[])text.Clone();
        for (int y = 1; y < 18; y++) blink[(y * 40 + 21) * 4] = 255;
        if (!Pixels.SameGlyph(blink, text, 40)) return 1;
        for (int x = 11; x < 20; x++) blink[(40 + x) * 4] = 255;
        if (Pixels.SameGlyph(blink, text, 40)) return 2;
        uint[] a = Enumerable.Range(20, 390).Select(i => (uint)i).ToArray();
        uint[] b = Enumerable.Range(33, 390).Select(i => (uint)i).ToArray();
        if (Pixels.Motion(a, b) != 13 || Pixels.Motion(b, a) != -13 || Pixels.Motion(a, a) != 0) return 3;
        try { Pixels.Motion(a, new uint[390]); return 4; }
        catch (InvalidDataException) { /* ambiguous motion must fail */ }

        // A desktop update with the previous result still visible cannot
        // certify a filter, even if UIA already sees the right page.
        long start = Stopwatch.Frequency;
        Trace.Frame old = new(start + 1, [1], [1], null);
        Trace.Frame result = new(start + 2, [2], [2], null);
        var baseline = old with { Time = start - 1 };
        Trace.Proof proof = new(start + 3, result with { Time = start + 4 }, result with { Time = start * 2 });
        var frames = Trace.Classify([old, result], start, start * 2, 0, baseline, proof, true);
        if (frames[0][1] is not false || frames[1][1] is not true || (long)frames[1][0] != start + 2) return 6;
        bool Rejected(List<Trace.Frame> updates, Trace.Proof observations)
        {
            try { Trace.Classify(updates, start, start * 2, 0, baseline, observations, true); }
            catch (InvalidDataException) { return true; }
            return false;
        }
        var stale = new Trace.Proof(start + 3, old with { Time = start + 4 }, old with { Time = start * 2 });
        if (!Rejected([old], stale) || !Rejected([old], proof) || !Rejected([], proof) ||
            !Rejected([result with { Body = [3] }], proof) ||
            !Rejected([result], proof with { Last = stale.Last }) ||
            !Rejected([result, old with { Time = start + 5 }], proof) ||
            !Rejected([result with { Time = start + 5 }], proof)) return 7;

        // A same-count switch must not certify a third (wrong) layout just
        // because a later presentation eventually converged on the target.
        var grid = result with { Count = old.Count };
        var switched = new Trace.Proof(start + 3, grid with { Time = start + 4 }, grid with { Time = start * 2 });
        try
        {
            Trace.Classify([old with { Body = [3] }, grid], start, start * 2, 0, baseline, switched, false, native: true);
            return 9;
        }
        catch (InvalidDataException) { }

        var pending = old with { Body = [9], Count = [9], BlankPanel = true };
        var updates = Trace.Classify([pending, result], start, start * 2, 0, baseline, proof, true, native: true);
        if (updates[0][1] is not false || updates[1][1] is not true) return 10;
        if (!Invalid(() => Trace.Classify([pending, result], start, start * 2, 0, baseline, proof, true,
            native: true, emptyCaption: [9]))) return 15;
        try
        {
            Trace.Classify([pending with { Count = result.Count }, result], start, start * 2, 0, baseline, proof, true, native: true);
            return 11;
        }
        catch (InvalidDataException) { }

        // Exercise the same UIA-to-manifest decision as the live recorder:
        // an intact count and first row must not hide a wrong next row.
        var step = System.Text.Json.JsonSerializer.Deserialize<System.Text.Json.JsonElement>(
            """{"expected":{"layout":"list","total":2,"anchor":"PH00001","pageIds":["PH00001","PH00002"]}}""");
        new Page(["PH00001", "PH00002"], 2, "PH00001", "list").Expect(step);
        try { new Page(["PH00001", "PH00003"], 2, "PH00001", "list").Expect(step); }
        catch (InvalidDataException) { return 0; }
        return 5;
    }
}

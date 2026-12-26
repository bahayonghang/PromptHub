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

    internal static int Run()
    {
        if (!TitleMovement()) return 8;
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

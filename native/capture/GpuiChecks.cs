// No live window, storage, UIA provider or input on this path.
static class GpuiChecks
{
    static void Reject(Action check)
    {
        try { check(); }
        catch (InvalidDataException) { return; }
        throw new InvalidDataException("A bad observation was accepted");
    }

    static void Presentations()
    {
        Box area = new(0, 0, 1, 1);
        GpuiShot Shot(long time, byte value) => new(time, area, [value, 0, 0, 0]);
        byte[] Color(byte value) => Shot(1, value).Inspect(p => p.Hash(area));
        var a = new GpuiAttempt("settings", 1)
        {
            Control = new("nav-settings", "", area, true, false, null, null, null),
            Ready = 2, Down = 3, Activation = 8, Checked = 12, Confirmed = 20,
            Before = Shot(1, 1), Hover = Color(1), Held = Color(2), Reference = new(area, Color(3), default, [])
        };
        var frames = new GpuiFrames(area);
        void Present(long time, byte value) => Shot(time, value).Inspect(p => { frames.Collect(time, p); return true; });
        System.Text.Json.JsonElement Classify(long until) => System.Text.Json.JsonSerializer.SerializeToElement(
            frames.Classify(a, 0, new Dictionary<string, GpuiReference>(), until));
        Present(4, 1); // Hover is not press.
        Present(5, 2);
        Present(9, 3);
        // A rollback during preparation of the next input is still a regression.
        Present(21, 1);
        Present(22, 3);
        Present(24, 2); // Exactly at the next down: belongs to the next attempt.
        var result = Classify(24);
        var sequence = result.GetProperty("frames");
        if (!result.GetProperty("stale").GetBoolean() || result.TryGetProperty("effects", out _) ||
            sequence.GetArrayLength() != 5 || sequence[0][1].GetBoolean() || !sequence[1][1].GetBoolean() ||
            !sequence[2][2].GetBoolean() || sequence[3][2].GetBoolean() || !sequence[4][2].GetBoolean())
            throw new InvalidDataException();
        a.Down = 24;
        a.Activation = 94;
        a.Before = Shot(23, 1);
        a.Checked = a.Confirmed = null;
        Present(154, 3); // 60 ms after release: past the former 22 ms checkpoint.
        result = Classify(164);
        sequence = result.GetProperty("frames");
        if (result.GetProperty("stale").GetBoolean() || !sequence[0][1].GetBoolean() ||
            sequence[0][0].GetInt64() != 24 || !sequence[1][2].GetBoolean()) throw new InvalidDataException();
        a.Down = 164;
        a.Activation = 234;
        a.Before = Shot(163, 1);
        Present(170, 3);
        if (!Classify(304).GetProperty("stale").GetBoolean()) throw new InvalidDataException();

        // Moving to Back unhovers the switch; a disappearing Saved receipt
        // must not be mistaken for that harmless change.
        Box pair = new(0, 0, 2, 1), receipt = new(1, 0, 1, 1);
        GpuiShot Saved(byte toggle, byte label) => new(1, pair, [toggle, 0, 0, 0, label, 0, 0, 0]);
        var reference = new GpuiReference(area, Color(3), default, [], receipt, Saved(3, 4).Inspect(p => p.Hash(receipt)));
        if (!Saved(3, 4).Inspect(reference.Matches) || Saved(3, 5).Inspect(reference.Matches))
            throw new InvalidDataException();
        var toggle = new GpuiAttempt("off", 1)
        {
            Control = new("", "Auto-save", area, true, false, null, true, null),
            Down = 3, Activation = 8, Checked = 10, Confirmed = 20, Reference = reference,
            Before = Saved(1, 0)
        };
        var back = new GpuiAttempt("return-off", 21)
        {
            Aim = 22, Before = Saved(2, 4), Down = 30, Checked = 40
        };
        bool Regressed(byte label)
        {
            var history = new GpuiFrames(pair);
            Saved(3, 4).Inspect(p => { history.Collect(9, p); return true; });
            Saved(2, label).Inspect(p => { history.Collect(23, p); return true; });
            return System.Text.Json.JsonSerializer.SerializeToElement(history.Classify(toggle, 0,
                new Dictionary<string, GpuiReference>(), back.Down, back)).GetProperty("stale").GetBoolean();
        }
        if (Regressed(4) || !Regressed(5)) throw new InvalidDataException();
    }

    static void ResultAndProbe()
    {
        var client = new Box(0, 0, 280, 200);
        GpuiNode Node(string id, string name, Box box) => new(id, name, box, true, false, null, null, null);
        var count = Node("search-results", "1 to 25 of 25", new(0, 170, 100, 20));
        var previous = Node("page-previous", "", new(180, 170, 40, 20)) with { Enabled = false };
        GpuiView Page(GpuiNode status, GpuiNode button) => new(client, [
            Node("", "Prompt library", new(0, 0, 20, 20)) with { Selected = true },
            Node("nav-settings", "", new(20, 0, 20, 20)),
            Node("search-input", "", new(40, 0, 120, 20)) with { Value = "" },
            Node("layout-list", "", new(170, 0, 30, 20)) with { Toggled = true },
            Node("layout-grid", "", new(210, 0, 30, 20)) with { Toggled = false },
            Node("prompt-list", "", new(0, 30, 270, 130)),
            Node("prompt-row-PH00001", "PH00001 x", new(0, 30, 240, 50)),
            Node("prompt-row-PH00002", "PH00002 a", new(0, 80, 240, 50)), status, button
        ], baseline: true);
        var view = Page(count, previous);
        view.Expect("library", 25);
        GpuiShot Image(byte total, byte control, byte body = 1)
        {
            var data = new byte[client.Width * client.Height * 4];
            void Mark(Box box, byte color) => data[4 * (box.Y * client.Width + box.X)] = color;
            Mark(count.Area, total);
            Mark(previous.Area, control);
            Mark(view.Region, body);
            return new(1, client, data);
        }
        var correct = Image(25, 1);
        var reference = GpuiReference.From(correct, view, false);
        var probe = new GpuiAttempt("disabled", 1)
        {
            Down = 10, Activation = 80, Control = previous, Before = correct, Reference = reference,
            Hover = correct.Inspect(p => p.Hash(previous.Area))
        };
        System.Text.Json.JsonElement Observe(GpuiAttempt a, params (long Tick, GpuiShot Image)[] sequence)
        {
            var frames = new GpuiFrames(client);
            foreach (var (tick, image) in sequence)
                image.Inspect(p => { frames.Collect(tick, p); return true; });
            return System.Text.Json.JsonSerializer.SerializeToElement(frames.Classify(a, 0,
                new Dictionary<string, GpuiReference>(), 200));
        }
        var changed = Image(25, 2);
        probe.ExpectDisabled(view, correct);
        Reject(() => probe.ExpectDisabled(Page(count, previous with { Enabled = true }), correct));
        Reject(() => probe.ExpectDisabled(Page(count, previous with { Area = new(181, 170, 40, 20) }), correct));
        Reject(() => probe.ExpectDisabled(view, changed));
        var held = Observe(probe, (15, changed), (25, correct));
        var after = Observe(probe, (100, changed), (120, correct));
        if (!held.GetProperty("stale").GetBoolean() || !held.GetProperty("frames")[0][1].GetBoolean() ||
            !after.GetProperty("stale").GetBoolean() || Observe(probe, (100, correct)).GetProperty("stale").GetBoolean())
            throw new InvalidDataException("Disabled control changed without a row change");

        var remove = new GpuiAttempt("remove", 1)
        {
            Down = 10, Activation = 80, Control = previous with { Enabled = true }, Reference = reference,
            Before = Image(5, 1, 9), Hover = probe.Hover, Held = changed.Inspect(p => p.Hash(previous.Area))
        };
        var oldCount = Image(5, 1);
        var result = Observe(remove, (48, remove.Before), (73, Image(5, 2, 9)),
            (92, oldCount), (108, correct), (145, oldCount), (151, correct));
        var sequence = result.GetProperty("frames");
        if (sequence[0][1].GetBoolean() || !sequence[1][1].GetBoolean() ||
            sequence[2][2].GetBoolean() || !sequence[3][2].GetBoolean() ||
            sequence[4][2].GetBoolean() || !result.GetProperty("stale").GetBoolean())
            throw new InvalidDataException("Late press or count-only regression was missed");
        remove.Held = remove.Hover;
        var ambiguous = Observe(remove, (48, remove.Before), (73, Image(5, 2, 9)), (108, correct)).GetProperty("frames");
        if (ambiguous[0][1].GetBoolean() || ambiguous[1][1].GetBoolean())
            throw new InvalidDataException("Hover or an unverified change was counted as press");
        Reject(() => Page(count with { Area = default }, previous).Expect("library", 25));
    }

    static void LiveBounds()
    {
        // The four measured edges are 10, 20, 56 and 57 in device pixels.
        var rect = new System.Windows.Rect(10.4, 20.4, 45.4, 36.4);
        var expected = new Box(10, 20, 46, 37);
        GpuiView.CheckLiveBounds(expected, rect);
        Reject(() => GpuiView.CheckLiveBounds(expected with { Width = 45 }, rect));
        Reject(() => GpuiView.CheckLiveBounds(expected with { Height = 36 }, rect));
        Reject(() => GpuiView.CheckLiveBounds(expected, System.Windows.Rect.Empty));
        Reject(() => GpuiView.CheckLiveBounds(default, new System.Windows.Rect(0, 0, 0, 0)));
    }

    static void ReadingBands()
    {
        // The fixed, default 1200 x 800 case expects three columns.
        // Two titles at the same height do not prove the third cell exists.
        Box client = new(0, 0, 1200, 800);
        GpuiNode N(string id, string name, Box area) => new(id, name, area, true, false, null, null, null);
        GpuiNode[] shell = [
            N("", "Prompt library", new(0, 0, 120, 32)) with { Selected = true },
            N("nav-settings", "", new(0, 740, 120, 32)),
            N("search-input", "", new(240, 8, 300, 32)) with { Value = "" },
            N("layout-list", "", new(800, 48, 48, 32)) with { Toggled = false },
            N("layout-grid", "", new(856, 48, 48, 32)) with { Toggled = true },
            N("search-results", "1 to 25 of 25", new(240, 740, 140, 32)),
            N("prompt-grid", "Prompt titles", new(240, 100, 960, 600)) with { Kind = System.Windows.Automation.ControlType.DataGrid }
        ];
        string Title(string id) => id + ((int.Parse(id.AsSpan(2)) % 4) switch {
            0 => " a ab", 2 => " a", _ => " x"
        });
        GpuiNode[] Card(string id, int x, int y) => [
            N($"prompt-cell-{id}", Title(id), new(x, y, 304, 172)),
            N($"prompt-card-{id}", Title(id) + " · Edit prompt", new(x, y, 304, 120))
                with { Kind = System.Windows.Automation.ControlType.Button },
            N($"prompt-reading-{id}", Title(id) + " · Preview", new(x+8, y+8, 288, 108)),
            N($"prompt-count-{id}", "Uses: 0", new(x+8, y+132, 140, 24)),
            N($"prompt-favorite-{id}", Title(id) + " · Favorite", new(x+176, y+124, 36, 36)),
            N($"prompt-copy-{id}", Title(id) + " · Copy", new(x+256, y+124, 36, 36))
        ];
        GpuiView Page(params GpuiNode[] rows) => new(client, [.. shell, .. rows], workbench: true);
        Reject(() => Page([.. Card("PH00001", 248, 108), .. Card("PH00002", 568, 108)]).Expect("grid", 25));
        string[] ids = Enumerable.Range(1, 25).Select(i => $"PH{i:00000}").ToArray();
        var cards = ids.Take(12).Select((id, i) => Card(id, 248 + 320*(i%3), 108 + 188*(i/3))).ToArray();
        var full = cards.SelectMany(cell => cell).ToArray();
        Page(full).Expect("grid", 25); // The clipped fourth band is excluded.
        var pencil = N("prompt-edit-PH00001", "Edit", new(464, 232, 36, 36));
        Reject(() => Page([.. full, pencil]).Expect("grid", 25));
        Reject(() => Page([.. full, pencil with { Id = "prompt-show-info-PH00001", Name = "Info" }]).Expect("grid", 25));
        foreach (var part in new[] { "reading", "favorite", "copy" })
            Reject(() => Page(full.Select(n => n.Id == $"prompt-{part}-PH00002" ?
                n with { Name = "PH00002 a ab · Wrong title" } : n).ToArray()).Expect("grid", 25));
        Reject(() => Page(full.Select(n => n.Id == "prompt-card-PH00002" ?
            n with { Kind = System.Windows.Automation.ControlType.ListItem } : n).ToArray()).Expect("grid", 25));
        Reject(() => Page(full.Select(n => n.Id == "prompt-card-PH00002" ?
            n with { Name = "PH00002 x · Open" } : n).ToArray()).Expect("grid", 25));
        Reject(() => Page(full.Select(n => n.Id == "prompt-card-PH00002" ?
            n with { Name = "PH00001 x · Open" } : n).ToArray()).Expect("grid", 25));
        Reject(() => Page(full.Select(n => n.Id == "prompt-copy-PH00001" ?
            n with { Area = new(426, 232, 36, 36) } : n).ToArray()).Expect("grid", 25));
        // A 100-pixel gap cannot turn a single surviving band into a full viewport.
        var shifted = ids.Take(3).SelectMany((id, i) => Card(id, 248 + 320*i, 200)).ToArray();
        Reject(() => Page(shifted).Expect("grid", 25));
        // A partially scrolled band above the viewport creates a legitimate
        // gap. The following bands still advance by the physical stride.
        GpuiNode[] Scrolled(int count) => ids.Skip(3).Take(count).SelectMany((id, i) =>
            Card(id, 248 + 320*(i%3), 200 + 188*(i/3))).ToArray();
        Box grid = new(240, 100, 960, 600);
        Page(Scrolled(6)).MeasureBands(grid, ids, true, 3, offset: true);
        Reject(() => Page(Scrolled(3)).MeasureBands(grid, ids, true, 3, offset: true));
        foreach (uint dpi in new uint[] { 120, 144 })
        {
            int Scale(int value) => (int)Math.Round(value * (double)dpi / 96);
            Box Scaled(Box b) => new(Scale(b.X), Scale(b.Y), Scale(b.Width), Scale(b.Height));
            var cells = full.Select(n => n with { Area = Scaled(n.Area) }).ToArray();
            var scaled = new GpuiView(Scaled(client), cells, dpi: dpi, workbench: true);
            if (scaled.MeasureBands(Scaled(grid), ids, true, 3).Length != 3)
                throw new InvalidDataException("Wrong number of scaled bands");
        }
        Reject(() => Page(cards.Take(6).SelectMany(cell => cell).ToArray()).Expect("grid", 25));
        Reject(() => Page(full.Select(n => n with { Id = n.Id.Replace("00008", "00024") }).ToArray()).Expect("grid", 25));
        Reject(() => Page(full.Where(n => !n.Id.EndsWith("09")).ToArray()).Expect("grid", 25));
        Reject(() => Page([.. full, full[0]]).Expect("grid", 25));
        Reject(() => Page(full.Select(n => n with { Id = n.Id.Replace("00008", "00010") }).ToArray()).Expect("grid", 25));
        Reject(() => Page(full.Select(n => n.Id == "prompt-copy-PH00009" ?
            n with { Area = n.Area with { X = 1180 } } : n).ToArray()).Expect("grid", 25));
        foreach (string part in new[] { "cell", "card", "reading", "count", "favorite", "copy" })
            Reject(() => Page(full.Where(n => n.Id != $"prompt-{part}-PH00008").ToArray()).Expect("grid", 25));
        var wrongRole = shell.Select(n => n.Id == "prompt-grid" ? n with { Kind = null } : n);
        Reject(() => new GpuiView(client, [.. wrongRole, .. full], workbench: true).Expect("grid", 25));
        foreach (int columns in new[] { 1, 2, 3, 4 })
        {
            var panel = new Box(0, 100, 160*columns, 380);
            // Explicit page order, including a partial final band. The bounds
            // are scaled to fit four columns without changing the page.
            var page = ids[5..(5 + columns + 1)];
            var cells = page.SelectMany((id, i) => Card(id, 8 + 320*(i%columns), 108 + 188*(i/columns)))
                .Select(n => n with { Area = n.Area with { X = n.Area.X / 2, Width = n.Area.Width / 2 } }).ToArray();
            var observed = Page(cells).MeasureBands(panel, page, true, columns);
            if (observed.Length != 2 || !observed[0].SequenceEqual(page[..columns]) ||
                !observed[1].SequenceEqual(page[columns..])) throw new InvalidDataException();
            Page(cells.Where(n => n.Id.EndsWith(page[0], StringComparison.Ordinal)).ToArray())
                .MeasureBands(panel, page[..1], true, columns);
            Reject(() => Page(cells).MeasureBands(panel, page.Reverse().ToArray(), true, columns));
        }

        GpuiNode[] Row(string id, int y) => [
            N($"prompt-cell-{id}", Title(id), new(240, y, 960, 56)),
            N($"prompt-row-{id}", Title(id) + " · Edit prompt", new(240, y, 800, 56))
                with { Kind = System.Windows.Automation.ControlType.Button },
            N($"prompt-reading-{id}", Title(id) + " · Preview", new(256, y+6, 632, 44)),
            N($"prompt-count-{id}", "Uses: 0", new(900, y+18, 100, 20)),
            N($"prompt-favorite-{id}", Title(id) + " · Favorite", new(1052, y+10, 36, 36)),
            N($"prompt-copy-{id}", Title(id) + " · Copy", new(1132, y+10, 36, 36))
        ];
        GpuiNode[] rows = ids.Take(12).SelectMany((id, i) => Row(id, 100 + 56*i)).ToArray();
        var viewport = new Box(240, 100, 960, 600);
        if (Page(rows).MeasureBands(viewport, ids, false, 1).Length != 10) throw new InvalidDataException();
        Reject(() => Page(rows.Select(n => n.Id == "prompt-row-PH00001" ?
            n with { Name = "PH00002 a · Open" } : n).ToArray()).MeasureBands(viewport, ids, false, 1));
        Reject(() => Page(rows.Select(n => n.Id == "prompt-reading-PH00002" ?
            n with { Name = "PH00001 x · Preview" } : n).ToArray()).MeasureBands(viewport, ids, false, 1));
        Reject(() => Page(rows.Select(n => n.Id == "prompt-favorite-PH00001" ?
            n with { Id = "prompt-favorite-PH00022" } : n).ToArray()).MeasureBands(viewport, ids, false, 1));
        Reject(() => Page(rows.Select(n => n.Id == "prompt-row-PH00001" ?
            n with { Area = n.Area with { Width = 840 } } : n).ToArray()).MeasureBands(viewport, ids, false, 1));
        var historical = rows.Concat(ids.Take(12).Select((id, i) =>
            N($"prompt-edit-{id}", "Edit", new(1092, 110 + 56*i, 36, 36)))).ToArray();
        new GpuiView(client, historical).MeasureBands(viewport, ids, false, 1);
        Reject(() => new GpuiView(client, rows).MeasureBands(viewport, ids, false, 1));
        Reject(() => Page(rows.Select(n => n.Id == "prompt-copy-PH00010" ?
            n with { Area = n.Area with { X = 1180 } } : n).ToArray()).MeasureBands(viewport, ids, false, 1));
        Reject(() => Page(rows.Select(n => n.Id == "prompt-count-PH00010" ?
            n with { Area = n.Area with { X = 850 } } : n).ToArray()).MeasureBands(viewport, ids, false, 1));
    }

    static void WorkbenchGeneral()
    {
        Box client = new(0, 0, 1200, 800);
        GpuiNode N(string id, string name, int x, int y) =>
            new(id, name, new(x, y, 180, 32), true, false, null, null, null);
        var general = N("nav-general", "General & System", 16, 72) with { Selected = true };
        var appearance = N("nav-appearance", "Appearance", 16, 112) with { Selected = false };
        var back = N("nav-back", "Back to library", 248, 16) with { Kind = System.Windows.Automation.ControlType.Button };
        var toggle = N("settings-auto-save", "Auto-save", 600, 168);
        GpuiView Page(GpuiNode tab, params GpuiNode[] controls) =>
            new(client, [tab, appearance, back, .. controls], workbench: true);

        foreach (bool on in new[] { false, true })
        {
            var control = toggle with { Toggled = on };
            var receipt = N(on ? "autosave-saved-on" : "autosave-saved-off", "Saved", 600, 204);
            var stale = receipt with { Id = on ? "autosave-saved-off" : "autosave-saved-on" };
            string opened = on ? "general-on" : "general-off";
            string saved = on ? "saved-on" : "saved-off";
            Page(general, control).Expect(opened, 25);
            var outcome = Page(general, control, receipt, N("", "Saved", 600, 420));
            outcome.Expect(saved, 25);
            if (outcome.Region != control.Area || outcome.Detail != receipt.Area)
                throw new InvalidDataException("Auto-save and its receipt must both anchor the readback");

            Reject(() => Page(general with { Name = "General" }, control).Expect(opened, 25));
            Reject(() => Page(general with { Id = "nav-system" }, control).Expect(opened, 25));
            Reject(() => Page(general with { Selected = false }, control, receipt,
                N("nav-security", "Security", 16, 152) with { Selected = true }).Expect(saved, 25));
            Reject(() => Page(general).Expect(opened, 25));
            Reject(() => Page(general, control with { Name = "Start minimized" }).Expect(opened, 25));
            Reject(() => Page(general, control with { Id = "" }).Expect(opened, 25));
            Reject(() => Page(general, control with { Enabled = false }).Expect(opened, 25));
            Reject(() => Page(general, control with { Area = new(1190, 168, 180, 32) }).Expect(opened, 25));
            Reject(() => Page(general, control with { Toggled = null }).Expect(opened, 25));
            Reject(() => Page(general, control with { Toggled = !on }, receipt).Expect(saved, 25));
            Reject(() => Page(general, control).Expect(saved, 25));
            Reject(() => Page(general, control, receipt with { Id = "" }).Expect(saved, 25));
            Reject(() => Page(general, control, stale).Expect(opened, 25));
            Reject(() => Page(general, control, stale).Expect(saved, 25));
            Reject(() => Page(general, control, stale, receipt).Expect(saved, 25));
            Reject(() => Page(general, control, receipt with { Name = "Saving…" }).Expect(saved, 25));
            Reject(() => Page(general, control, receipt with { Area = default }).Expect(saved, 25));
            Reject(() => new GpuiView(client, [general, appearance, back, control, receipt]).Expect(saved, 25));
        }
    }

    static void WorkbenchBack()
    {
        Box client = new(0, 0, 1200, 800);
        GpuiNode N(string id, string name, int x, int y) =>
            new(id, name, new(x, y, 152, 36), true, false, null, null, null);
        var back = N("nav-back", "Back to library", 428, 32) with { Kind = System.Windows.Automation.ControlType.Button };
        GpuiView.CheckLiveButton(back, back.Name, back.Kind);
        Reject(() => GpuiView.CheckLiveButton(back, "Close", back.Kind));
        Reject(() => GpuiView.CheckLiveButton(back, back.Name, System.Windows.Automation.ControlType.Text));
        foreach (bool appearance in new[] { false, true })
        {
            GpuiView Page(GpuiNode target) => new(client, [
                N("nav-general", "General & System", 16, 72) with { Selected = !appearance },
                N("nav-appearance", "Appearance", 16, 112) with { Selected = appearance },
                appearance ? N("", "Color mode: Light", 600, 148) :
                    N("settings-auto-save", "Auto-save", 600, 148) with { Toggled = true },
                target], workbench: true);
            string state = appearance ? "appearance" : "general-on";
            Page(back).Expect(state, 25);
            if (Page(back).Target("back") != back) throw new InvalidDataException();
            Reject(() => Page(back with { Id = "other" }).Expect(state, 25));
            Reject(() => Page(back with { Name = "Quit" }).Expect(state, 25));
            Reject(() => Page(back with { Enabled = false }).Expect(state, 25));
            Reject(() => Page(back with { Kind = System.Windows.Automation.ControlType.Text }).Expect(state, 25));
            Reject(() => Page(back with { Area = default }).Expect(state, 25));
            Reject(() => Page(back with { Area = new(1180, 30, 64, 36) }).Expect(state, 25));
        }
    }

    static void Cadence()
    {
        var cases = new List<GpuiAttempt>();
        foreach (string name in new[] { "settings", "appearance", "back" })
            cases.Add(new(name, 1));
        long origin = Stopwatch.Frequency;
        long step = 140 * origin / 1000;
        long late = 4 * origin / 1000;
        GpuiReplay.Schedule(cases, System.Text.Json.JsonSerializer.SerializeToElement(new[] { 140, 140 }),
            (a, due) => a.Down = due == 0 ? origin : due + (a.Name == "appearance" ? late : 0));
        if (cases[1].Down != origin + step + late || cases[2].Down != origin + 2 * step)
            throw new InvalidDataException();
        // An intermediate read ending at or after the next down must stop
        // the local run before any further input, even inside readyMs.
        foreach (long overrun in new[] { 0L, late })
        {
            int sent = 0;
            try
            {
                GpuiReplay.Schedule(cases, System.Text.Json.JsonSerializer.SerializeToElement(new[] { 140, 140 }),
                    (a, due) => { a.Down = due == 0 ? origin : due; sent++; },
                    (previous, _, due) => previous.Checked = due + overrun);
                throw new InvalidDataException("Late observation accepted");
            }
            catch (TimeoutException) when (sent == 1) { }
        }
    }

    static void WorkbenchCommands()
    {
        Box client = new(0, 0, 1200, 800);
        GpuiNode N(string id, string name, int x, int y) =>
            new(id, name, new(x, y, 180, 36), true, false, null, null, null);
        var tab = N("nav-commands", "Commands", 16, 300) with { Selected = true };
        var back = N("nav-back", "Back to library", 270, 16) with { Kind = System.Windows.Automation.ControlType.Button };
        var lookup = N("commands-input", "Search all prompts", 280, 172) with {
            Focused = true, Kind = System.Windows.Automation.ControlType.Edit
        };
        GpuiView Page(params GpuiNode[] controls) => new(client, controls, workbench: true);
        var commands = Page(tab, back, lookup);
        commands.Expect("commands", 0);
        Reject(() => Page(tab, back).Expect("commands", 0));
        Reject(() => Page(tab, lookup).Expect("commands", 0));
        Reject(() => Page(tab, back with { Name = "Close" }, lookup).Expect("commands", 0));
        Reject(() => Page(tab, back with { Id = "old-back" }, lookup).Expect("commands", 0));
        Reject(() => Page(tab, back with { Area = new(1180, 10, 180, 36) }, lookup).Expect("commands", 0));
        Reject(() => Page(tab with { Selected = false }, back, lookup).Expect("commands", 0));
        Reject(() => Page(tab with { Name = "Security" }, back, lookup).Expect("commands", 0));
        Reject(() => Page(tab with { Id = "nav-security" }, back, lookup).Expect("commands", 0));
        Reject(() => Page(tab, back, lookup with { Id = "settings-search" }).Expect("commands", 0));
        Reject(() => Page(tab, back, lookup with { Focused = false }).Expect("commands", 0));
        Reject(() => Page(tab, back, lookup with { Enabled = false }).Expect("commands", 0));
        Reject(() => Page(tab, back, lookup with { Area = new(1100, 12, 180, 36) }).Expect("commands", 0));
        Reject(() => Page(tab, back, lookup, N("command-palette", "", 200, 100)).Expect("commands", 0));
        var link = tab with { Selected = null, Kind = System.Windows.Automation.ControlType.Button };
        Reject(() => Page(tab with { Selected = false }).Target("nav-commands"));
        GpuiNode[] shell = [N("nav-library", "Prompt library", 16, 64) with { Selected = true },
            N("nav-settings", "Settings", 16, 640), N("search-input", "", 260, 80) with { Value = "" },
            N("search-results", "No prompts yet", 240, 136), N("prompt-new", "New", 16, 20)];
        var library = Page([link, .. shell]);
        library.Expect("library", 0);
        Reject(() => Page([link, lookup, .. shell]).Expect("library", 0));
        Reject(() => commands.Expect("library", 0));
        Reject(() => library.Expect("commands", 0));
        var oldOpen = new GpuiAttempt("open", 1);
        var oldClose = new GpuiAttempt("close", 1);
        if (oldOpen.Target != "nav-palette" || oldOpen.Outcome != "palette" ||
            oldClose.Target != "palette-close" || oldClose.Source != "palette") throw new InvalidDataException();
        foreach (var sequence in GpuiRelease.Plan.GetProperty("sequences").EnumerateArray())
        {
            var actions = sequence.GetProperty("steps").EnumerateArray()
                .Select(s => s.GetString()!).Where(s => s is "open" or "close")
                .Select(s => new GpuiAttempt(s, 1, workbench: true)).ToList();
            if (actions.Count == 0) continue;
            bool burst = sequence.GetProperty("mode").GetString() == "burst";
            int sent = 0, observed = 0;
            var current = library;
            void Click(GpuiAttempt a, long due)
            {
                current.Expect(a.Source, 0);
                bool opening = current == library;
                if (a.Name != (opening ? "commands-open" : "commands-back") ||
                    current.Target(a.Target) != (opening ? link : back)) throw new InvalidDataException();
                a.Down = due == 0 ? Stopwatch.Frequency : due;
                current = opening ? commands : library;
                current.Expect(a.Outcome, 0);
                sent++;
            }
            if (burst)
                GpuiReplay.Schedule(actions, sequence.GetProperty("intervalsMs"), Click, (last, next, due) => {
                    current.Expect(last.Outcome, 0);
                    current.Expect(next.Source, 0);
                    if (due <= last.Down) throw new InvalidDataException();
                    last.Checked = due - 1;
                    observed++;
                });
            else foreach (var action in actions) Click(action, 0);
            if (sent != (burst ? 4 : 2) || observed != (burst ? 3 : 0) || current != library)
                throw new InvalidDataException("Incomplete Commands round trip");
        }
    }

    static void WorkbenchFavorites()
    {
        Box client = new(0, 0, 1200, 800);
        GpuiNode N(string id, string name, Box area) => new(id, name, area, true, false, null, null, null);
        string Title(string id) => id + ((int.Parse(id.AsSpan(2)) % 4) switch {
            0 => " a ab", 2 => " a", _ => " x"
        });
        GpuiNode[] Row(string id, int y) => [
            N($"prompt-cell-{id}", Title(id), new(240, y, 960, 56)),
            N($"prompt-row-{id}", Title(id) + " · Edit prompt", new(240, y, 800, 56))
                with { Kind = System.Windows.Automation.ControlType.Button },
            N($"prompt-reading-{id}", Title(id) + " · Preview", new(256, y+6, 632, 44)),
            N($"prompt-count-{id}", "Uses: 0", new(900, y+18, 100, 20)),
            N($"prompt-favorite-{id}", Title(id) + " · Favorite", new(1052, y+10, 36, 36)),
            N($"prompt-copy-{id}", Title(id) + " · Copy", new(1132, y+10, 36, 36))
        ];
        string[] favorites = ["PH00005", "PH00010", "PH00015", "PH00020", "PH00025"];
        GpuiNode[] rows = favorites.SelectMany((id, i) => Row(id, 100 + 56*i)).ToArray();
        GpuiNode[] controls = [
            N("nav-settings", "Settings", new(0, 740, 120, 32)),
            N("search-input", "", new(240, 8, 300, 32)) with { Value = "" },
            N("remove-favorites", "Remove Favorites", new(240, 48, 120, 32)),
            N("layout-list", "", new(800, 48, 48, 32)) with { Toggled = true },
            N("layout-grid", "", new(856, 48, 48, 32)) with { Toggled = false },
            N("search-results", "1 to 5 of 5", new(240, 740, 140, 32)),
            N("prompt-list", "Prompt titles", new(240, 100, 960, 600))
        ];
        var library = N("nav-library", "Prompt library", new(0, 0, 120, 32)) with { Selected = false };
        GpuiView Current(GpuiNode tab, params GpuiNode[] extra) =>
            new(client, [tab, .. controls, .. rows, .. extra], workbench: true);
        Current(library).Expect("favorites", 25);
        Reject(() => Current(library with { Selected = true }).Expect("favorites", 25));
        Reject(() => Current(library, N("nav-dashboard", "Dashboard", new(0, 40, 120, 32)) with { Selected = true }).Expect("favorites", 25));
        Reject(() => Current(library with { Enabled = false }).Expect("favorites", 25));
        Reject(() => new GpuiView(client, [.. controls, .. rows], workbench: true).Expect("favorites", 25));
        Reject(() => new GpuiView(client, [library, .. controls.Where(n => n.Id != "remove-favorites"), .. rows], workbench: true).Expect("favorites", 25));
        Reject(() => new GpuiView(client, [library, .. controls.Select(n => n.Id == "search-results" ? n with { Name = "1 to 4 of 4" } : n), .. rows], workbench: true).Expect("favorites", 25));

        // Pinned baseline builds still mark Prompt library as selected while filtered.
        var baselineRows = favorites.Select((id, i) => N($"prompt-row-{id}", Title(id), new(240, 100 + 56*i, 800, 56))).ToArray();
        new GpuiView(client, [library with { Selected = true }, .. controls, .. baselineRows], baseline: true).Expect("favorites", 25);
        Reject(() => new GpuiView(client, [library, .. controls, .. baselineRows], baseline: true).Expect("favorites", 25));

        // Non-Favorites filtered List, Grid and no-matches pages also leave Prompt library unselected.
        var allCount = N("search-results", "1 to 5 of 5", new(240, 740, 140, 32));
        GpuiNode[] listRows = Enumerable.Range(1, 5).SelectMany((n, i) => Row($"PH{n:00000}", 100 + 56 * i)).ToArray();
        var listControls = controls.Select(n => n.Id switch {
            "remove-favorites" => N("remove-folder", "Remove folder", new(240, 48, 120, 32)),
            "search-results" => allCount,
            _ => n
        }).ToArray();
        new GpuiView(client, [library, .. listControls, .. listRows], workbench: true).Expect("library", 5);
        Reject(() => new GpuiView(client, [library with { Selected = true }, .. listControls, .. listRows], workbench: true).Expect("library", 5));
        var baselineListRows = Enumerable.Range(1, 5).Select((n, i) => N($"prompt-row-PH{n:00000}", Title($"PH{n:00000}"), new(240, 100 + 56 * i, 800, 56))).ToArray();
        new GpuiView(client, [library with { Selected = true }, .. listControls, .. baselineListRows], baseline: true).Expect("library", 5);

        GpuiNode[] Card(string id, int x, int y) => [
            N($"prompt-cell-{id}", Title(id), new(x, y, 304, 172)),
            N($"prompt-card-{id}", Title(id) + " · Edit prompt", new(x, y, 304, 120))
                with { Kind = System.Windows.Automation.ControlType.Button },
            N($"prompt-reading-{id}", Title(id) + " · Preview", new(x + 8, y + 8, 288, 108)),
            N($"prompt-count-{id}", "Uses: 0", new(x + 8, y + 132, 140, 24)),
            N($"prompt-favorite-{id}", Title(id) + " · Favorite", new(x + 176, y + 124, 36, 36)),
            N($"prompt-copy-{id}", Title(id) + " · Copy", new(x + 256, y + 124, 36, 36))
        ];
        var gridCards = Enumerable.Range(1, 5).SelectMany((n, i) => Card($"PH{n:00000}", 248 + 320 * (i % 3), 108 + 188 * (i / 3))).ToArray();
        var gridControls = controls.Select(n => n.Id switch {
            "remove-favorites" => N("remove-tag-alpha", "Remove alpha", new(240, 48, 120, 32)),
            "layout-list" => n with { Toggled = false },
            "layout-grid" => n with { Toggled = true },
            "prompt-list" => N("prompt-grid", "Prompt titles", new(240, 100, 960, 600)) with { Kind = System.Windows.Automation.ControlType.DataGrid },
            "search-results" => allCount,
            _ => n
        }).ToArray();
        new GpuiView(client, [library, .. gridControls, .. gridCards], workbench: true).Expect("grid", 5);
        Reject(() => new GpuiView(client, [library with { Selected = true }, .. gridControls, .. gridCards], workbench: true).Expect("grid", 5));
        Reject(() => new GpuiView(client, [library, .. gridControls.Where(n => n.Id != "remove-tag-alpha"), .. gridCards], workbench: true).Expect("grid", 5));

        GpuiNode[] emptyFiltered = [
            library,
            N("nav-settings", "Settings", new(0, 740, 120, 32)),
            N("search-input", "", new(240, 8, 300, 32)) with { Value = "abc" },
            N("remove-tag-alpha", "Remove alpha", new(240, 48, 120, 32)),
            N("search-results", "No prompts found", new(240, 360, 180, 32)),
            N("search-reset", "Reset filters", new(240, 400, 120, 32))
        ];
        new GpuiView(client, emptyFiltered, workbench: true).Expect("abc", 25);
        Reject(() => new GpuiView(client, [library with { Selected = true }, .. emptyFiltered.Skip(1)], workbench: true).Expect("abc", 25));
        Reject(() => new GpuiView(client, emptyFiltered.Where(n => n.Id != "remove-tag-alpha").ToArray(), workbench: true).Expect("abc", 25));
    }

    static void DiagnosticDpi()
    {
        static bool Never() => throw new InvalidDataException("Unexpected DPI override");
        // A process that already chose its DPI mode rejects a second change.
        if (!Input.DpiReady(true, () => false, () => true, () => true) ||
            Input.DpiReady(true, () => false, () => true, () => false) ||
            Input.DpiReady(true, () => false, () => false, Never) ||
            Input.DpiReady(false, () => false, Never, Never) ||
            !Input.DpiReady(false, () => true, Never, Never) ||
            !Input.DpiReady(true, () => true, Never, () => true) ||
            Input.DpiReady(true, () => true, Never, () => false))
            throw new InvalidDataException("Wrong DPI policy for the replay mode");
    }

    internal static void Run()
    {
        // A local diagnostic accepts the same logical client on a scaled
        // primary monitor, never a clipped window or an installed pair.
        var scaled = new Box(100, 80, 1500, 1000);
        GpuiReplay.CheckClient(scaled, 2560, 1440, 120);
        var patch = new Box(12, 21, 20, 16);
        var shot = new GpuiShot(1, patch, new byte[patch.Width * patch.Height * 4]);
        var blank = shot.Inspect(p => GpuiReplay.Tiles(patch, p));
        shot.Data[(5 * patch.Width + 18) * 4] = 255;
        var changed = shot.Inspect(p => GpuiReplay.Tiles(patch, p));
        if (!Enumerable.Range(0, 16).Where(i => blank[i] != changed[i]).SequenceEqual([7]))
            throw new InvalidDataException();
        Reject(() => GpuiReplay.CheckClient(scaled, 2560, 1440, 96));
        Reject(() => GpuiReplay.CheckClient(scaled, 1500, 1440, 120));
        Reject(() => GpuiReplay.CheckClient(scaled, 2560, 1000, 120));
        Reject(() => GpuiReplay.CheckClient(scaled with { X = -1 }, 2560, 1440, 120));
        DiagnosticDpi();
        LiveBounds();
        ReadingBands();
        WorkbenchGeneral();
        WorkbenchBack();
        Cadence();
        WorkbenchCommands();
        WorkbenchFavorites();
        ResultAndProbe();
        Presentations();
        var client = new Box(10, 10, 1200, 800);
        GpuiNode N(string id, string name = "", int x = 300, int y = 40, int w = 120, int h = 30) =>
            new(id, name, new(x, y, w, h), true, false, null, null, null);
        GpuiNode[] shell = [N("nav-settings", x: 30, y: 700), N("search-input") with { Value = "" },
            N("", "Prompt library", 30, 110) with { Selected = true }];
        GpuiView View(params GpuiNode[] nodes) => new(client, [.. shell, .. nodes], baseline: true);
        var status = N("search-results", "Loading prompts…", 320, 400);
        // Retired UIA descendants make the whole sample unusable; never turn
        // a provider failure or missing required control into a successful read.
        var ready = View(status);
        int startupReads = 0;
        GpuiView StartupSample() => ++startupReads == 1
            ? throw new COMException("retired startup node", unchecked((int)0x80040201))
            : ready;
        if (GpuiReplay.Startup(StartupSample, Stopwatch.GetTimestamp() + Stopwatch.Frequency, true) != ready ||
            startupReads != 2) throw new InvalidDataException();
        Reject(() => GpuiReplay.Startup(() => throw new InvalidDataException(), long.MaxValue, true));
        try
        {
            GpuiReplay.Startup(() => throw new COMException("invalid", unchecked((int)0x80004005)), long.MaxValue, true);
            throw new InvalidDataException();
        }
        catch (COMException ex) when (ex.HResult == unchecked((int)0x80004005)) { }
        if (GpuiReplay.Transition(() => throw new System.Runtime.InteropServices.COMException(
                "retired", unchecked((int)0x80040201)), long.MaxValue) != null ||
            GpuiReplay.Transition(() => ready, long.MaxValue) != ready ||
            GpuiReplay.Transition(() => ready, Stopwatch.GetTimestamp() - 1) != null)
            throw new InvalidDataException();
        Reject(() => GpuiReplay.Transition(() => throw new InvalidDataException(), long.MaxValue));
        if (View(status).State != "loading" || View(status with { Name = "Could not load prompts · DB" },
            N("search-retry")).State != "failure") throw new InvalidDataException();
        if (!GpuiView.IsAriaBusy("busy=true") ||
            !GpuiView.IsAriaBusy("live=polite;busy=true;atomic=false") ||
            !GpuiView.IsAriaBusy(" busy = TRUE ") ||
            GpuiView.IsAriaBusy("busy=false") ||
            GpuiView.IsAriaBusy("busy=true2") ||
            GpuiView.IsAriaBusy("notbusy=true") ||
            GpuiView.IsAriaBusy("") ||
            GpuiView.IsAriaBusy(null) ||
            GpuiView.IsAriaBusy(new object()))
            throw new InvalidDataException("Wrong AriaProperties busy parsing");
        var retained = new GpuiNode[] {
            N("search-results", "1 to 25 of 25", 320, 740),
            N("search-refresh", "Refresh", 700, 40),
            N("prompt-list", "Prompt titles", 240, 128, 960, 600),
            N("prompt-row-PH00001", "PH00001 x", 240, 128, 420, 52),
        };
        if (View(retained).State != "library") throw new InvalidDataException();
        if (View(retained.Select(n => n.Id == "search-refresh" ? n with { Busy = true } : n).ToArray()).State != "loading")
            throw new InvalidDataException("Busy refresh must report loading while rows stay mounted");
        if (View(retained.Select(n => n.Id == "search-results" ? n with { Busy = true } : n).ToArray()).State != "loading")
            throw new InvalidDataException("Busy status must report loading while rows stay mounted");
        if (View([status with { Name = "Could not load prompts · DB", Busy = true }, N("search-retry")]).State != "loading")
            throw new InvalidDataException("Busy failure retry must report loading");
        if (View([status with { Name = "Could not load prompts · DB" }, N("search-refresh", "Refresh", 700, 40) with { Busy = true }, N("search-retry")]).State != "loading")
            throw new InvalidDataException("Busy refresh over failure must report loading");
        var empty = status with { Name = "No prompts yet" };
        Reject(() => View(empty).Expect("library", 0));
        View(empty, N("prompt-new")).Expect("library", 0);
        var none = status with { Name = "No prompts found" };
        Reject(() => View(none, N("search-reset")).Expect("library", 0));
        Reject(() => View(none).Expect("abc", 25));
        var searching = shell.Select(n => n.Id == "search-input" ? n with { Value = "abc" } : n).ToArray();
        new GpuiView(client, [.. searching, none, N("search-reset")]).Expect("abc", 25);
        Reject(() => new GpuiView(client, [.. searching, none]).Expect("abc", 25));
        foreach (int left in new[] { 210, 280 })
        {
            GpuiNode[] populated = [N("search-results", "1 to 25 of 25", left, 740),
                N("layout-list", x: 800, y: 90) with { Toggled = true },
                N("layout-grid", x: 940, y: 90) with { Toggled = false },
                N("prompt-list", "Prompt titles", left, 128, 1200-left, 600),
                N("prompt-row-PH00001", "PH00001 x", left, 128, 420, 52),
                N("prompt-row-PH00002", "PH00002 a", left, 184, 420, 52),
                N("page-previous", x: 880, y: 740) with { Enabled = false }];
            var view = View(populated);
            view.Expect("library", 25);
            if (view.Viewport.X != left || view.State != "library") throw new InvalidDataException();
            var firstPage = populated.Select(n => n.Id == "search-results" ? n with { Name = "1 to 50 of 10000" } : n).ToArray();
            var next = N("page-next", x: 1020, y: 740);
            View([.. firstPage, next]).Expect("library", 10000);
            Reject(() => View(firstPage).Expect("library", 10000));
            Reject(() => View([.. firstPage, next with { Enabled = false }]).Expect("library", 10000));
            Reject(() => View([.. firstPage, next with { Area = new(1200, 740, 120, 30) }]).Expect("library", 10000));
            Reject(() => View(populated.Where(n => n.Id != "layout-list").ToArray()).Expect("library", 25));
            Reject(() => View(populated.Where(n => n.Id != "prompt-list").ToArray()).Expect("library", 25));
            Reject(() => View(populated.Select(n => n.Id.EndsWith("02") ? n with { Name = "PH00004 a" } : n).ToArray()).Expect("library", 25));
            Reject(() => View(populated.Select(n => n.Id == "prompt-list" ? n with { Area = new(10, 10, 2, 1) } : n).ToArray()).Expect("library", 25));
        }
        GpuiNode[] general = [N("", "General") with { Selected = true }, N("", "Appearance"),
            N("", "Back to library"), N("", "Auto-save") with { Toggled = true }];
        new GpuiView(client, general).Expect("general-on", 25);
        Reject(() => new GpuiView(client, general).Expect("saved-on", 25));
        var receipt = N("", "Saved", 430, 80);
        var saved = new GpuiView(client, [.. general, receipt]);
        saved.Expect("saved-on", 25);
        if (saved.Detail != receipt.Area) throw new InvalidDataException();
        Reject(() => new GpuiView(client, general).Expect("appearance", 25));
        Reject(() => new GpuiView(client, general[..^1]).Expect("general-on", 25));
        var pair = new GpuiPair("gpui", "release", "nsis", new('a',40), new('1',64), new('2',64), new('3',64), new('4',64));
        var install = new GpuiInstall("nsis", @"C:\Lab\Installed", @"C:\Lab\Installed\prompthub.exe",
            @"C:\Lab\Installed\prompthub-helper.exe", pair.source, pair.exeSha256, pair.helperSha256, true, true);
        pair.Check(install.desktop, install);
        Reject(() => pair.Check(@"C:\Lab\Stage\prompthub.exe", install));
        Reject(() => pair.Check(install.desktop, null));
        Reject(() => pair.Check(install.desktop, install with { helperSha256 = pair.exeSha256 }));
        Reject(() => (pair with { adapter = "web" }).Check(install.desktop, install));
        Reject(() => (pair with { profile = "smoke" }).Check(install.desktop, install));
        Reject(() => pair.Check(install.desktop, install with { registered = false }));
        Reject(() => pair.Check(install.desktop, install with { helper = @"C:\Lab\Stage\prompthub-helper.exe" }));
        if (!GpuiFrames.Pressed([1,2,3], [3,2,1], [3,2,1]) || GpuiFrames.Pressed([1,2,3], [1,2,3], [1,2,3]) ||
            GpuiFrames.Pressed([1,2,3], [3,2,1], [4,5,6])) throw new InvalidDataException();
    }
}

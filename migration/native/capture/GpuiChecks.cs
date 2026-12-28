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
        var a = new GpuiAttempt("settings", "nav-settings", "library", "general-on", "page", 1)
        {
            Control = new("nav-settings", "", area, true, false, null, null, null),
            Ready = 2, Down = 3, Dispatch = 8, Checked = 12, Confirmed = 20,
            Before = Shot(1, 1), Hover = Color(1), Held = Color(2), Reference = new(area, Color(3), default, [])
        };
        var frames = new GpuiFrames(area);
        void Present(long time, byte value) => Shot(time, value).Inspect(p => { frames.Collect(time, p); return true; });
        System.Text.Json.JsonElement Classify() => System.Text.Json.JsonSerializer.SerializeToElement(
            frames.Classify(a, 0, new Dictionary<string, GpuiReference>()));
        Present(4, 1); // Hover is not press.
        Present(5, 2);
        Present(9, 3);
        var result = Classify();
        var sequence = result.GetProperty("frames");
        if (result.GetProperty("stale").GetBoolean() || result.GetProperty("effects").GetArrayLength() != 1 ||
            sequence[0][1].GetBoolean() || !sequence[1][1].GetBoolean() || !sequence[2][2].GetBoolean())
            throw new InvalidDataException();
        Present(13, 1);
        Present(14, 3);
        result = Classify();
        if (!result.GetProperty("stale").GetBoolean() || result.GetProperty("effects").GetArrayLength() != 2)
            throw new InvalidDataException();
        var early = new GpuiFrames(area);
        Shot(6, 3).Inspect(p => { early.Collect(6, p); return true; });
        if (!System.Text.Json.JsonSerializer.SerializeToElement(early.Classify(a, 0, new Dictionary<string, GpuiReference>()))
            .GetProperty("stale").GetBoolean()) throw new InvalidDataException();
    }

    internal static void Run()
    {
        _ = GpuiRelease.Plan();
        Presentations();
        var client = new Box(10, 10, 1200, 800);
        GpuiNode N(string id, string name = "", int x = 300, int y = 40, int w = 120, int h = 30) =>
            new(id, name, new(x, y, w, h), true, false, null, null, null);
        GpuiNode[] shell = [N("nav-settings", x: 30, y: 700), N("search-input") with { Value = "" },
            N("", "Prompt library", 30, 110) with { Selected = true }];
        GpuiView View(params GpuiNode[] nodes) => new(client, [.. shell, .. nodes]);
        var status = N("search-results", "Loading prompts…", 320, 400);
        if (View(status).State != "loading" || View(status with { Name = "Could not load prompts · DB" },
            N("search-retry")).State != "failure") throw new InvalidDataException();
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
            Reject(() => View(populated.Where(n => n.Id != "layout-list").ToArray()).Expect("library", 25));
            Reject(() => View(populated.Where(n => n.Id != "prompt-list").ToArray()).Expect("library", 25));
            Reject(() => View(populated.Select(n => n.Id.EndsWith("02") ? n with { Name = "PH00004 a" } : n).ToArray()).Expect("library", 25));
            Reject(() => View(populated.Select(n => n.Id == "prompt-list" ? n with { Area = new(10, 10, 2, 1) } : n).ToArray()).Expect("library", 25));
        }
        GpuiNode[] general = [N("", "General") with { Selected = true }, N("", "Appearance"),
            N("", "Back to library"), N("", "Auto-save") with { Toggled = true }];
        new GpuiView(client, general).Expect("general-on", 25);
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

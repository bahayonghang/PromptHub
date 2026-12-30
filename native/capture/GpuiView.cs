using System.Windows.Automation;

sealed record GpuiNode(string Id, string Name, Box Area, bool Enabled, bool Focused,
    bool? Selected, bool? Toggled, string? Value, AutomationElement? Element = null,
    ControlType? Kind = null, bool Busy = false);

// Keep UIA extraction separate from semantic decisions: the same decisions run
// on synthetic trees. Never retain provider strings or coordinates in reports.
sealed partial class GpuiView(Box client, GpuiNode[] nodes, bool baseline = false, uint dpi = 96,
    bool workbench = false)
{
    static readonly AutomationProperty? AriaPropertiesProperty = AutomationProperty.LookupById(30102);

    internal static bool IsAriaBusy(object? value)
    {
        if (value is not string properties || properties.Length == 0) return false;
        foreach (var entry in properties.Split(';'))
        {
            var pair = entry.Split('=', 2);
            if (pair.Length == 2 && pair[0].Trim().Equals("busy", StringComparison.OrdinalIgnoreCase))
                return pair[1].Trim().Equals("true", StringComparison.OrdinalIgnoreCase);
        }
        return false;
    }

    internal static GpuiView Read(nint window, Input input, bool baseline, bool workbench)
    {
        var client = input.Client();
        var root = AutomationElement.FromHandle(window);
        var request = new CacheRequest();
        foreach (var p in new[] { AutomationElement.NameProperty, AutomationElement.AutomationIdProperty,
            AutomationElement.BoundingRectangleProperty, AutomationElement.ControlTypeProperty,
            AutomationElement.IsOffscreenProperty, AutomationElement.IsEnabledProperty, AutomationElement.HasKeyboardFocusProperty,
            SelectionItemPattern.IsSelectedProperty, TogglePattern.ToggleStateProperty, ValuePattern.ValueProperty }) request.Add(p);
        if (AriaPropertiesProperty != null) request.Add(AriaPropertiesProperty);
        List<GpuiNode> visible = [];
        using (request.Activate())
        foreach (AutomationElement e in root.FindAll(TreeScope.Descendants, Condition.TrueCondition))
        {
            var c = e.Cached;
            if (c.IsOffscreen) continue;
            Box area = DeviceBounds(c.BoundingRectangle);
            bool? selected = c.ControlType == ControlType.TabItem &&
                e.GetCachedPropertyValue(SelectionItemPattern.IsSelectedProperty, true) is bool s ? s : null;
            bool? toggled = e.GetCachedPropertyValue(TogglePattern.ToggleStateProperty, true) switch {
                ToggleState.On => true, ToggleState.Off => false, _ => null
            };
            string? value = c.AutomationId == "search-input" ? e.GetCachedPropertyValue(ValuePattern.ValueProperty, true) as string : null;
            bool busy = AriaPropertiesProperty != null &&
                IsAriaBusy(e.GetCachedPropertyValue(AriaPropertiesProperty, true));
            visible.Add(new(c.AutomationId, c.Name, area, c.IsEnabled, c.HasKeyboardFocus, selected, toggled, value, e, c.ControlType, busy));
        }
        return new(client, visible.ToArray(), baseline, input.Dpi, workbench);
    }

    static int Px(double v) => checked((int)Math.Round(v));

    // Fractional origins affect the far edge. Use the same snapped edges
    // for the cached UIA tree and the live provider after a press.
    static Box DeviceBounds(System.Windows.Rect r)
    {
        if (r.IsEmpty) return default;
        int left = Px(r.X), top = Px(r.Y);
        return new(left, top, checked(Px(r.Right) - left), checked(Px(r.Bottom) - top));
    }

    static int Right(Box b) => b.X + b.Width;
    static int Bottom(Box b) => b.Y + b.Height;
    static bool Contains(Box outer, Box b) => b.Width > 0 && b.Height > 0 && b.X >= outer.X && b.Y >= outer.Y &&
        Right(b) <= Right(outer) && Bottom(b) <= Bottom(outer);
    GpuiNode? Find(string id) => nodes.SingleOrDefault(n => n.Id == id);
    GpuiNode? Named(string name) => nodes.SingleOrDefault(n => n.Name == name &&
        (n.Selected != null || n.Toggled != null || n.Element == null || n.Element.Cached.ControlType == ControlType.Button));
    GpuiNode Visible(GpuiNode? n) => n != null && Contains(client, n.Area) ? n : throw new InvalidDataException();
    bool GeneralSelected => workbench
        ? Find("nav-general") is { Name: "General & System", Selected: true } tab && Contains(client, tab.Area)
        : nodes.Any(n => n.Selected == true && n.Name == "General");
    GpuiNode? AutoSave => workbench ? Find("settings-auto-save") : Named("Auto-save");
    internal GpuiNode Target(string id) => Visible(id switch {
        "appearance" => Named("Appearance"), "autosave" => AutoSave,
        "back" when workbench => Find("nav-back") is { Name: "Back to library", Enabled: true } back
            && back.Kind == ControlType.Button ? back : null,
        "back" => Named("Back to library"),
        "nav-commands" when workbench => Find(id) is { Name: "Commands", Enabled: true, Selected: not true } link
            && link.Kind == ControlType.Button ? link : null,
        "prompt-list" => new GpuiNode(id, "", Viewport, true, false, null, null, null, Find(id)?.Element),
        _ => Find(id)
    });

    // Do not equate a rectangle or the correct HWND with an unobstructed hit.
    internal static (int x, int y) Hit(GpuiNode node, Input input, bool move)
    {
        var b = node.Area;
        int x = b.X + b.Width/2, y = b.Y + b.Height/2;
        if (move) input.Move(x, y);
        if (Cursor.Position != new Point(x, y)) throw new InvalidDataException("cursor moved");
        var expected = node.Element ?? throw new InvalidDataException();
        if (expected.Current.IsOffscreen || expected.Current.IsEnabled != node.Enabled) throw new InvalidDataException("target changed");
        var point = new System.Windows.Point(x, y);
        for (var element = AutomationElement.FromPoint(point); element != null; element = TreeWalker.RawViewWalker.GetParent(element))
            if (Automation.Compare(element, expected)) return (x, y);
        throw new InvalidDataException("hit chain changed");
    }

    // A pressed control can be remounted. Check the live semantic hit chain
    // and measured bounds rather than dereferencing a retired provider.
    internal static void LiveHit(GpuiNode target, int x, int y, bool workbench = false)
    {
        if (Cursor.Position != new Point(x, y)) throw new InvalidDataException();
        var point = new System.Windows.Point(x, y);
        for (var e = AutomationElement.FromPoint(point); e != null; e = TreeWalker.RawViewWalker.GetParent(e))
        {
            var c = e.Current;
            if (target.Id.Length == 0 ? c.Name != target.Name : c.AutomationId != target.Id) continue;
            if (c.IsEnabled != target.Enabled || c.IsOffscreen) throw new InvalidDataException();
            if (workbench && target.Id is "nav-back" or "nav-commands")
                CheckLiveButton(target, c.Name, c.ControlType);
            CheckLiveBounds(target.Area, c.BoundingRectangle);
            return;
        }
        throw new InvalidDataException();
    }

    internal static void CheckLiveButton(GpuiNode target, string name, ControlType kind)
    {
        if (name != target.Name || kind != ControlType.Button) throw new InvalidDataException();
    }

    internal static void CheckLiveBounds(Box expected, System.Windows.Rect r)
    {
        if (expected.Width <= 0 || expected.Height <= 0 || DeviceBounds(r) != expected)
            throw new InvalidDataException();
    }

    internal bool StartupEligible => Find("nav-settings") is { Enabled: true } button && Contains(client, button.Area)
        && Find("command-palette") == null && nodes.Any(n => n.Selected == true && n.Name == "Prompt library");
    internal object Diagnostic => new {
        state = State, library = Find("nav-settings") != null,
        general = GeneralSelected, toggle = AutoSave?.Toggled, count = nodes.Length
    };
    internal string State
    {
        get
        {
            if (Find("command-palette") != null) return workbench ? "unknown" : "palette";
            if (workbench && (Find("nav-commands")?.Selected == true || Find("commands-input") != null))
            {
                if (Find("nav-commands") is not { Name: "Commands", Selected: true, Enabled: true } tab ||
                    !Contains(client, tab.Area) || Find("commands-input") is not { Focused: true, Enabled: true } lookup ||
                    lookup.Kind != ControlType.Edit || !Contains(client, lookup.Area)) return "unknown";
                return "commands";
            }
            if (GeneralSelected)
            {
                var toggle = AutoSave;
                if (workbench && (toggle is not { Name: "Auto-save", Enabled: true } || !Contains(client, toggle.Area)))
                    return "unknown";
                return toggle?.Toggled switch { true => "general-on", false => "general-off", _ => "unknown" };
            }
            if (nodes.Any(n => n.Selected == true && n.Name == "Appearance")) return "appearance";
            if (Find("search-refresh")?.Busy == true || Find("search-results")?.Busy == true)
                return "loading";
            if (Find("search-retry") != null) return "failure";
            var status = Find("search-results")?.Name;
            if (status == null) return "unknown";
            if (status == "Loading prompts…") return "loading";
            if (status.StartsWith("Could not", StringComparison.Ordinal)) return "failure";
            if (status is "No prompts yet" or "No prompts yet · 0") return "empty";
            if (status is "No prompts found" or "No prompts found · 0") return "no-matches";
            if (Find("prompt-grid") != null) return "grid";
            if (Find("remove-favorites") != null) return "favorites";
            return Find("search-input")?.Value switch { "a" => "a", "ab" => "ab", "" => "library", _ => "unknown" };
        }
    }

    internal Box Viewport { get; private set; }
    internal Box FirstRow { get; private set; }
    internal string Anchor { get; private set; } = "";
    internal Box Region { get; private set; }
    // The second required visual anchor is the result count or save receipt.
    internal Box Detail { get; private set; }
    internal Box Glyph
    {
        get
        {
            var b = Target("search-input").Area;
            if (b.Width < 100 || b.Height < 16) throw new InvalidDataException();
            return new(b.X + 4, b.Y + 3, 92, b.Height - 6);
        }
    }

    internal bool Matches(string expected, int size) => Matches(expected, size, out _);

    bool Matches(string expected, int size, out GpuiNode? receipt)
    {
        receipt = null;
        string state = expected switch {
            "library" when size == 0 => "empty", "abc" => "no-matches", "list-offset" or "down" => "library",
            "saved-on" => "general-on", "saved-off" => "general-off", _ => expected
        };
        if (State != state) return false;
        if (workbench && state is "general-on" or "general-off")
        {
            // A receipt for the next click must not already be present in its source.
            string id = state == "general-on" ? "autosave-saved-on" : "autosave-saved-off";
            foreach (var node in nodes)
            {
                if (node.Id is not ("autosave-saved-on" or "autosave-saved-off")) continue;
                if (node.Id != id || receipt != null || node.Name != "Saved" || !Contains(client, node.Area))
                    return false;
                receipt = node;
            }
            return expected == state || receipt != null;
        }
        if (expected.StartsWith("saved-", StringComparison.Ordinal))
            return nodes.Any(n => n.Name == "Saved") && Target("autosave").Enabled;
        if (state is "a" or "ab" or "library" or "favorites" or "grid")
        {
            int count = size / Step(state);
            return Find("search-results")?.Name == $"1 to {Math.Min(50, count)} of {count}";
        }
        return true;
    }

    bool HasRailFilter => nodes.Any(n =>
        n.Id is "remove-favorites" or "remove-folder" ||
        n.Id.StartsWith("remove-tag-", StringComparison.Ordinal));
    static int Step(string state) => GpuiRelease.Plan.GetProperty("querySteps")
        .GetProperty(state is "library" or "grid" ? "all" : state).GetInt32();
    internal void Expect(string expected, int size)
    {
        if (!Matches(expected, size, out var receipt)) throw new InvalidDataException();
        string state = State;
        if (state == "palette")
        {
            var dialog = Target("command-palette");
            var field = Target("palette-input");
            var close = Target("palette-close");
            if (!Contains(dialog.Area, field.Area) || !Contains(dialog.Area, close.Area) || !field.Focused)
                throw new InvalidDataException();
            Region = new(field.Area.X, close.Area.Y, close.Area.X - field.Area.X, close.Area.Height);
            if (!Contains(dialog.Area, Region)) throw new InvalidDataException();
            return;
        }
        if (!baseline && (state == "favorites" || (state is "library" or "a" or "ab" or "grid" or "no-matches" && HasRailFilter)))
        {
            // Filtered Library pages leave Prompt library unselected in #83+.
            if (nodes.Any(n => n.Selected == true)) throw new InvalidDataException();
            var library = Visible(Find("nav-library") ?? Named("Prompt library"));
            if (!library.Enabled || library.Selected == true || !Target("nav-settings").Enabled)
                throw new InvalidDataException();
        }
        else
        {
            var tab = Visible(nodes.SingleOrDefault(n => n.Selected == true));
            if (state == "commands")
            {
                // Anchor on the selected destination and Back, not a blinking caret.
                Region = tab.Area;
                Detail = Target("back").Area;
                return;
            }
            if (state is "general-on" or "general-off" or "appearance")
            {
                Target("back");
                Target("appearance");
                Region = state == "appearance" ? Visible(Named("Color mode: Light")).Area : Target("autosave").Area;
                if (expected.StartsWith("saved-", StringComparison.Ordinal))
                    Detail = Visible(workbench ? receipt : nodes.SingleOrDefault(n => n.Name == "Saved")).Area;
                return;
            }
            if (tab.Name != "Prompt library" || !Target("nav-settings").Enabled) throw new InvalidDataException();
        }
        var search = Target("search-input");
        if (!search.Enabled || search.Value != (expected is "a" or "ab" or "abc" ? expected : ""))
            throw new InvalidDataException();
        var status = Find("search-results") ?? throw new InvalidDataException();
        if (state is "empty" or "no-matches")
        {
            if (Find("prompt-list") != null || Find("prompt-grid") != null) throw new InvalidDataException();
            var action = Target(state == "empty" ? "prompt-new" : "search-reset");
            if (!action.Enabled) throw new InvalidDataException();
            Region = Contains(client, status.Area) ? status.Area : action.Area;
            return;
        }
        Detail = Visible(status).Area;
        int step = Step(state);
        if (size / step > 50 && !Target("page-next").Enabled) throw new InvalidDataException();
        var grid = state == "grid";
        var cards = Target("layout-grid");
        var list = Target("layout-list");
        if (!cards.Enabled || !list.Enabled || cards.Toggled != grid || list.Toggled != !grid ||
            (Find("remove-favorites") != null) != (state == "favorites")) throw new InvalidDataException();
        var panel = Find(grid ? "prompt-grid" : "prompt-list") ?? throw new InvalidDataException();
        string prefix = grid ? "prompt-card-" : "prompt-row-";
        var rows = nodes.Where(n => n.Id.StartsWith(prefix, StringComparison.Ordinal) && n.Area.Width > 0)
            .OrderBy(n => n.Area.Y).ThenBy(n => n.Area.X).ToArray();
        if (rows.Length == 0) throw new InvalidDataException();
        int top = Math.Max(Bottom(list.Area), Bottom(cards.Area));
        var footer = Find("page-previous") ?? status;
        int left = rows.Min(n => n.Area.X);
        Viewport = panel.Area.Width > 0 ? panel.Area : new(left, top, Right(client) - left, Visible(footer).Area.Y - top);
        if (!Contains(client, Viewport) || Viewport.Y < top || Viewport.Height < 100 || Viewport.Width < 200)
            throw new InvalidDataException();
        bool offset = expected is "list-offset" or "down";
        if (!baseline)
        {
            if (grid && panel.Kind != ControlType.DataGrid) throw new InvalidDataException("Grid semantics");
            // The sealed replay always uses default settings and a 1200-unit
            // client. Do not infer columns or page order from surviving nodes.
            string[] page = Enumerable.Range(1, Math.Min(50, size / step)).Select(i => $"PH{i*step:00000}").ToArray();
            MeasureBands(Viewport, page, grid, grid ? 3 : 1, offset);
            return;
        }

        // Only the exact pinned reference predates the per-ID bounds.
        var visible = rows.Where(n => Contains(Viewport, n.Area)).ToArray();
        if (visible.Length == 0) throw new InvalidDataException();
        FirstRow = visible[0].Area;
        Anchor = visible[0].Id[prefix.Length..];
        int first = 1;
        if (offset && (!Anchor.StartsWith("PH", StringComparison.Ordinal) || !int.TryParse(Anchor.AsSpan(2), out first)))
            throw new InvalidDataException();
        if (first < 1 || first + visible.Length - 1 > Math.Min(50, size / step)) throw new InvalidDataException();
        for (int i = 0; i < visible.Length; i++)
        {
            string id = $"PH{(first+i)*step:00000}";
            if (visible[i].Id != prefix + id || !visible[i].Name.StartsWith(id + " ", StringComparison.Ordinal)
                || !visible[i].Enabled || (i > 0 && visible[i-1].Area.Y == visible[i].Area.Y && !grid))
                throw new InvalidDataException();
        }
        if (visible.Length < 2 || grid != (visible[1].Area.Y == FirstRow.Y)) throw new InvalidDataException();
        Region = new(Viewport.X, FirstRow.Y, Viewport.Width, Bottom(visible[^1].Area) - FirstRow.Y);
    }
}

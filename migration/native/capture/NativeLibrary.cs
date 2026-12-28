using System.Text.Json;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;

// AccessKit exposes the mounted portion of the list, not ScrollPattern or
// offscreen data. Observe only complete bands, in screen order, at 96 DPI.
sealed class NativeLibrary : Library
{
    readonly Input input;
    readonly nint window;
    readonly string keyword;
    readonly Box client;
    readonly Rect viewport;
    readonly AutomationElement[] elements, options;
    readonly AutomationElement search;
    readonly int columns, pitch;
    internal override Box Body { get; }
    internal override Box Count { get; }
    internal override Box Glyph { get; }
    internal override Page Result { get; }

    internal static int Total(string label)
    {
        if (label == "No prompts found · 0") return 0;
        var match = Regex.Match(label, @"\A1 to ([1-9][0-9]?) of ([1-9][0-9]{0,4})\z");
        if (!match.Success || !int.TryParse(match.Groups[2].Value, out int count) || count > 10000 ||
            int.Parse(match.Groups[1].Value) != Math.Min(50, count)) throw new InvalidDataException();
        return count;
    }

    static Rect Bounds(AutomationElement e) => e.Cached.BoundingRectangle;
    static bool Visible(AutomationElement e) => !e.Cached.IsOffscreen && Bounds(e) is { Width: > 0, Height: > 0 };
    static bool Selected(AutomationElement e) => e.GetCachedPropertyValue(SelectionItemPattern.IsSelectedProperty, true)
        is bool selected ? selected : throw new InvalidDataException();
    static bool Pressed(AutomationElement e) => e.GetCachedPropertyValue(TogglePattern.ToggleStateProperty, true) switch {
        ToggleState.On => true, ToggleState.Off => false, _ => throw new InvalidDataException()
    };
    AutomationElement ById(string id, ControlType type) => elements.Single(e =>
        e.Cached.AutomationId == id && e.Cached.ControlType == type);
    AutomationElement Button(string id) => ById(id, ControlType.Button);
    static int Px(double value) => checked((int)Math.Round(value));

    internal NativeLibrary(nint window, Input input, string keyword)
    {
        this.input = input;
        this.window = window;
        this.keyword = keyword;
        client = input.Client();
        var bounds = new Rect(client.X, client.Y, client.Width, client.Height);
        var root = AutomationElement.FromHandle(window);
        var request = new CacheRequest();
        foreach (var property in new[] { AutomationElement.NameProperty, AutomationElement.AutomationIdProperty,
            AutomationElement.ControlTypeProperty, AutomationElement.BoundingRectangleProperty,
            AutomationElement.IsEnabledProperty, AutomationElement.IsOffscreenProperty,
            SelectionItemPattern.IsSelectedProperty, TogglePattern.ToggleStateProperty }) request.Add(property);
        using (request.Activate())
            elements = root.FindAll(TreeScope.Descendants, new OrCondition(new[] { ControlType.Edit, ControlType.Button,
                ControlType.Text, ControlType.TabItem, ControlType.List, ControlType.ListItem }
                .Select(c => new PropertyCondition(AutomationElement.ControlTypeProperty, c)).ToArray()))
                .Cast<AutomationElement>().ToArray();
        var destination = elements.Single(e => e.Cached.ControlType == ControlType.TabItem && Selected(e));
        if (!Visible(destination) || destination.Cached.Name != "Prompt library") throw new InvalidDataException();
        search = ById("search-input", ControlType.Edit);
        if (search.Cached.Name != "Search prompts..." || !Visible(search) || !search.Cached.IsEnabled ||
            ((ValuePattern)search.GetCurrentPattern(ValuePattern.Pattern)).Current.Value != keyword)
            throw new InvalidDataException();
        var field = Bounds(search);
        if (field.Width < 110 || field.Height < 24) throw new InvalidDataException();
        Glyph = new(Px(field.Left) + 8, Px(field.Top) + 4, 96, Px(field.Height) - 8);
        var list = Button("layout-list");
        var cards = Button("layout-grid");
        bool grid = Pressed(cards);
        if (Pressed(list) == grid || !Visible(list) || !Visible(cards) || !list.Cached.IsEnabled ||
            !cards.Cached.IsEnabled || list.Cached.Name != "List" || cards.Cached.Name != "Grid")
            throw new InvalidDataException();
        var status = ById("search-results", ControlType.Text);
        int total = Total(status.Cached.Name);
        var next = Bounds(Button("page-next"));
        // AccessKit may expose no rectangle on the live text or list itself.
        // Bound the scroller by the mounted heading and pager: 4/8 padding
        // plus their 1px borders. The expanded rail is 200 logical pixels.
        int left = client.X + 200, top = Px(Bounds(cards).Bottom) + 5;
        int bottom = Px(next.Top) - 9;
        var clip = new Rect(left, top, client.Width - 200, bottom - top);
        Count = new(left + 20, Px(next.Top + next.Height / 2) - 12, 196, 24);
        Body = new(left + 2, top + 2, client.Width - 214, bottom - top - 4);
        if (Body.Height < 275 || Body.Width < 400 || !bounds.Contains(next) || !bounds.Contains(field) ||
            !bounds.Contains(clip) || next.Height < 20 || Math.Abs(field.Left - left - 20) > 2)
            throw new InvalidDataException();
        var panels = elements.Where(e => e.Cached.ControlType == ControlType.List &&
            e.Cached.AutomationId is "prompt-list" or "prompt-grid").ToArray();
        pitch = grid ? 100 : 56;
        if (total == 0)
        {
            if (panels.Length != 0 || elements.Any(IsOption)) throw new InvalidDataException();
            options = [];
            Result = new([], 0, null, grid ? "grid" : "list");
            return;
        }
        var panel = panels.Single();
        viewport = Bounds(panel) is { Width: > 0, Height: > 0 } actual ? Rect.Intersect(actual, clip) : clip;
        if (panel.Cached.Name != "Prompt titles" || panel.Cached.AutomationId != (grid ? "prompt-grid" : "prompt-list") ||
            Math.Abs(viewport.Left - left) > 1 || Math.Abs(viewport.Top - top) > 1 ||
            Math.Abs(viewport.Bottom - bottom) > 1 || Math.Abs(viewport.Width - clip.Width) > 2)
            throw new InvalidDataException();
        columns = grid ? Math.Clamp((int)(viewport.Width / 280), 1, 5) : 1;
        options = elements.Where(e => IsOption(e) && Visible(e) && Bounds(e).Top >= viewport.Top - 0.5 &&
            Bounds(e).Top + pitch <= viewport.Bottom + 0.5 && Bounds(e).Height >= pitch - (grid ? 47 : 2))
            .OrderBy(e => Bounds(e).Top).ThenBy(e => Bounds(e).Left).ToArray();
        if (options.Length == 0) throw new InvalidDataException();
        string[] ids = new string[options.Length];
        for (int i = 0; i < options.Length; i++)
        {
            var option = options[i];
            var rect = Bounds(option);
            var name = option.Cached.Name;
            if (!Regex.IsMatch(name, @"\APH[0-9]{5} ") || !option.Cached.IsEnabled || Selected(option) ||
                option.Cached.AutomationId != (grid ? "prompt-card-" : "prompt-row-") + name[..7] ||
                Math.Abs(rect.Top - Bounds(options[0]).Top - i / columns * pitch) > 1 ||
                Math.Abs(rect.Left - viewport.Left - i % columns * viewport.Width / columns) > 2 ||
                rect.Right > viewport.Right + 1 || rect.Bottom > viewport.Bottom + 1) throw new InvalidDataException();
            ids[i] = name[..7];
        }
        Result = new(ids, total, ids[0], grid ? "grid" : "list");
    }

    static bool IsOption(AutomationElement e) => e.Cached.ControlType == ControlType.ListItem &&
        (e.Cached.AutomationId.StartsWith("prompt-row-", StringComparison.Ordinal) ||
         e.Cached.AutomationId.StartsWith("prompt-card-", StringComparison.Ordinal));

    internal override void CheckAnchor()
    {
        if (options.Length > 0 && Math.Abs(Bounds(options[0]).Top - viewport.Top) > 1)
            throw new InvalidDataException();
    }

    internal override void ExpectViewport(JsonElement action)
    {
        CheckAnchor();
        var expected = action.GetProperty("expected").Deserialize<Page>()!;
        var filter = action.GetProperty("input").GetProperty("kind").GetString() switch {
            "folder" => "remove-folder", "tag" => "remove-tag-export", "favorite" => "remove-favorites", _ => null
        };
        var chips = elements.Where(e => e.Cached.ControlType == ControlType.Button &&
            e.Cached.AutomationId.StartsWith("remove-", StringComparison.Ordinal));
        if (chips.SingleOrDefault()?.Cached.AutomationId != filter || Result.layout != expected.layout ||
            Result.total != expected.total || Result.anchor != expected.anchor ||
            !expected.pageIds.AsSpan().StartsWith(Result.pageIds)) throw new InvalidDataException();
    }

    // Join only overlapping, forward-moving observations. Never fill missing
    // IDs from the fixture, even when the total and anchor agree.
    internal static void Append(List<string> ids, Page part, int total, string layout)
    {
        int index = part.pageIds.Length == 0 ? -1 : ids.IndexOf(part.pageIds[0]);
        int overlap = ids.Count - index;
        if (part.total != total || part.layout != layout || index < 0 || overlap >= part.pageIds.Length ||
            !CollectionsMarshal.AsSpan(ids)[index..].SequenceEqual(part.pageIds.AsSpan(0, overlap)))
            throw new InvalidDataException();
        ids.AddRange(part.pageIds.AsSpan(overlap));
    }

    NativeLibrary Read() => new(window, input, keyword);
    void Aim() => input.Move(Px(viewport.Left) + 16, Px(viewport.Top) + 18);
    void Wheel(int delta)
    {
        input.Wheel(delta);
        Thread.Sleep(220);
    }

    internal override Page Complete(JsonElement action)
    {
        ExpectViewport(action);
        int count = Math.Min(50, Result.total);
        if (options.Length >= count)
        {
            Result.Expect(action);
            return Result;
        }
        Aim();
        List<string> ids = new(count);
        ids.AddRange(Result.pageIds);
        var current = this;
        while (ids.Count < count)
        {
            Wheel(client.Width == 1200 ? -480 : -240);
            current = Read();
            if (current.viewport != viewport) throw new InvalidDataException();
            Append(ids, current.Result, Result.total, Result.layout);
        }
        var observed = Result with { pageIds = ids.ToArray() };
        observed.Expect(action);
        if (Math.Abs(Bounds(current.options[^1]).Top + pitch - viewport.Bottom) > 1)
            throw new InvalidDataException();
        Top();
        var restored = Read();
        restored.ExpectViewport(action);
        if (restored.viewport != viewport || !restored.Result.pageIds.SequenceEqual(Result.pageIds))
            throw new InvalidDataException();
        return observed;
    }

    internal override void Top()
    {
        Aim();
        Wheel(120 * 100);
        input.Move(Body.X + 10, Body.Y - 12);
        Thread.Sleep(100);
    }

    internal override (int offset, int range) Geometry(Page page)
    {
        if (page.layout != "list" || Result.layout != page.layout || page.total != Result.total || options.Length == 0)
            throw new InvalidDataException();
        int first = Array.IndexOf(page.pageIds, Result.anchor);
        if (first < 0 || !page.pageIds.AsSpan(first).StartsWith(Result.pageIds)) throw new InvalidDataException();
        int offset = first * pitch - Px(Bounds(options[0]).Top - viewport.Top);
        int range = pitch * page.pageIds.Length - Px(viewport.Height);
        if (offset < 0 || offset > range) throw new InvalidDataException();
        return (offset, range);
    }

    internal override void Center(Page page)
    {
        Aim();
        Wheel(-120);
        var (step, range) = Read().Geometry(page);
        if (step <= 0 || step > range / 3) throw new InvalidDataException();
        Wheel(-Px(120.0 * (range / 2.0 - step) / step));
        var measured = Read().Geometry(page);
        if (Math.Abs(measured.offset * 2 - range) > 4) throw new InvalidDataException();
    }

    internal override Box[] FirstTitles()
    {
        if (options.Length < 2 || client.Width != 1200) throw new InvalidDataException();
        Box Prefix(AutomationElement option)
        {
            var rect = Bounds(option);
            return new(Px(rect.Left) + (columns > 1 ? 12 : 20), Px(rect.Top + (rect.Height - 44) / 2), 54, 22);
        }
        return [Prefix(options[0]), Prefix(options[1])];
    }

    internal override void FocusSearch()
    {
        input.Click(search);
        Thread.Sleep(150);
        if (!search.Current.HasKeyboardFocus) throw new InvalidDataException();
    }

    internal override long Click(string label) => input.Click(Button(label switch {
        "List view" => "layout-list", "Grid view" => "layout-grid", "Studio" => "filter-folder-Studio",
        "export" => "filter-tag-export", "Favorites" => "filter-favorites", "All prompts" => "search-reset",
        _ => throw new InvalidDataException()
    }));

    internal void RequireRest()
    {
        if (search.Current.HasKeyboardFocus ||
            elements.Any(e => e.Cached.AutomationId == "search-reset")) throw new InvalidDataException();
    }

    internal override object Window()
    {
        CheckAnchor();
        var bounds = new Rect(client.X, client.Y, client.Width, client.Height);
        double start = Bounds(Button("prompt-new")).Bottom + 12;
        var rail = Rect.Intersect(bounds, new Rect(client.X, start, viewport.Left - client.X,
            Bounds(Button("nav-settings")).Top - 12 - start));
        bool Actionable(AutomationElement e, Rect area) => Visible(e) && e.Cached.IsEnabled &&
            area.Contains(Bounds(e)) && e.TryGetClickablePoint(out var p) && Bounds(e).Contains(p) && area.Contains(p);
        object State(AutomationElement e, Rect area)
        {
            bool visible = Visible(e) && area.IntersectsWith(Bounds(e));
            return new { visible, actionable = visible && Actionable(e, area) };
        }
        var controls = new {
            search = State(search, bounds), list = State(Button("layout-list"), bounds), grid = State(Button("layout-grid"), bounds),
            folder = State(Button("filter-folder-Studio"), rail), tag = State(Button("filter-tag-export"), rail),
            favorites = State(Button("filter-favorites"), rail)
        };
        var rows = new List<object>();
        for (int i = 0; i < options.Length; i++)
        {
            string id = Result.pageIds[i];
            var band = new Rect(viewport.Left, Bounds(options[i]).Top, viewport.Width, pitch);
            bool locked = int.Parse(id.AsSpan(2)) % 11 == 0;
            // Older candidates used one Details control for both states.
            string openId = (locked ? "prompt-show-info-" : "prompt-edit-") + id;
            var openButton = elements.Single(e => e.Cached.ControlType == ControlType.Button &&
                (e.Cached.AutomationId == openId || e.Cached.AutomationId == "prompt-details-" + id));
            var copyButton = Button("prompt-copy-" + id);
            var star = Button("prompt-favorite-" + id);
            bool open = Actionable(openButton, band) && Actionable(options[i], band);
            bool copy = Actionable(copyButton, band), favorite = Actionable(star, band);
            bool unlockLabel = copyButton.Cached.Name == "Unlock to copy" ||
                copyButton.Cached.Name.StartsWith("Unlock to copy: " + id + " ", StringComparison.Ordinal);
            if (!open || !favorite || copy == locked || !Visible(copyButton) || !band.Contains(Bounds(copyButton)) ||
                copyButton.Cached.IsEnabled == locked || unlockLabel != locked)
                throw new InvalidDataException();
            rows.Add(new { id, open, copy, favorite });
        }
        return new { width = client.Width, height = client.Height, offset = 0, rows, controls };
    }
}

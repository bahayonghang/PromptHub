using System.Text.Json;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;

record Page(string[] pageIds, int total, string? anchor, string layout)
{
    internal void Expect(JsonElement step)
    {
        var expected = step.GetProperty("expected").Deserialize<Page>()!;
        if (total != expected.total || anchor != expected.anchor || layout != expected.layout ||
            !pageIds.SequenceEqual(expected.pageIds)) throw new InvalidDataException();
    }
}

// Both providers share exactly one input / presentation pipeline. A virtual
// provider can verify only the mounted prefix until observation has stopped.
abstract class Library
{
    internal abstract Page Result { get; }
    internal abstract Box Body { get; }
    internal abstract Box Glyph { get; }
    internal virtual Box Count => new(Body.X, Body.Y + Body.Height - 28, 150, 24);
    internal abstract long Click(string label);
    internal abstract void FocusSearch();
    internal abstract Box[] FirstTitles();
    internal abstract void CheckAnchor();
    internal abstract object Window();
    internal abstract (int offset, int range) Geometry(Page page);
    internal abstract void Top();
    internal abstract void Center(Page page);

    internal virtual void ExpectViewport(JsonElement action)
    {
        Result.Expect(action);
        CheckAnchor();
    }

    internal virtual Page Complete(JsonElement action)
    {
        ExpectViewport(action);
        return Result;
    }
}

// Cache one UIA tree read per observation. Text, names and rectangles never
// cross the evidence boundary; only fixture IDs and constrained observations do.
sealed class WebLibrary : Library
{
    readonly AutomationElement[] elements, titles;
    readonly Input input;
    readonly Box client;
    readonly AutomationElement search;
    readonly (AutomationElement node, ScrollPattern pattern)? scroll;
    internal override Page Result { get; }
    internal override Box Body { get; }
    internal override Box Glyph { get; }
    static readonly Regex Title = new(@"^PH[0-9]{5} ");
    static readonly Regex Range = new(@"^([01])-([0-9]+) of ([0-9]+)$");

    static bool Button(AutomationElement element) => element.Cached.ControlType == ControlType.Button;
    static bool Usable(AutomationElement element) => element.Cached.IsEnabled && !element.Cached.IsOffscreen
        && !element.Cached.BoundingRectangle.IsEmpty;

    internal WebLibrary(nint window, Input input, string keyword = "")
    {
        this.input = input;
        client = input.Client();
        var root = AutomationElement.FromHandle(window);
        var request = new CacheRequest();
        request.Add(AutomationElement.NameProperty);
        request.Add(AutomationElement.ControlTypeProperty);
        request.Add(AutomationElement.BoundingRectangleProperty);
        request.Add(AutomationElement.IsEnabledProperty);
        request.Add(AutomationElement.IsOffscreenProperty);
        using (request.Activate())
        {
            elements = root.FindAll(TreeScope.Descendants, new OrCondition(
                new[] { ControlType.Button, ControlType.Text, ControlType.Edit }
                    .Select(c => new PropertyCondition(AutomationElement.ControlTypeProperty, c)).ToArray()))
                .Cast<AutomationElement>().ToArray();
        }
        search = elements.Single(e => e.Cached.ControlType == ControlType.Edit && e.Cached.Name == "Search prompts...");
        if (!Usable(search) || ((ValuePattern)search.GetCurrentPattern(ValuePattern.Pattern)).Current.Value != keyword)
            throw new InvalidDataException();
        var field = search.Cached.BoundingRectangle;
        int left = (int)field.Left, top = (int)field.Bottom + 9;
        Body = new(left, top, client.X + client.Width - left - 20, client.Y + client.Height - top - 5);
        Glyph = new(left + 26, (int)field.Top + 3, 80, (int)field.Height - 6);
        var range = elements.Where(e => e.Cached.ControlType == ControlType.Text && Usable(e))
            .Select(e => Range.Match(e.Cached.Name)).Single(m => m.Success);
        titles = elements.Where(e => Button(e) && Title.IsMatch(e.Cached.Name)).ToArray();
        string[] ids = titles.Select(t => t.Cached.Name[..7]).ToArray();
        int count = int.Parse(range.Groups[3].Value);
        if (int.Parse(range.Groups[1].Value) != (count == 0 ? 0 : 1) ||
            int.Parse(range.Groups[2].Value) != ids.Length || ids.Length != Math.Min(count, 50))
            throw new InvalidDataException();
        if (count == 0 && !elements.Any(e => e.Cached.Name == "No prompts found" && Usable(e)))
            throw new InvalidDataException();
        bool grid = Pressed("Grid view");
        if (Pressed("List view") == grid) throw new InvalidDataException();
        if (ids.Length >= 2 && client.Width == 1200)
        {
            var a = titles[0].Cached.BoundingRectangle;
            var b = titles[1].Cached.BoundingRectangle;
            if (a.IsEmpty || b.IsEmpty || (grid ? b.Left <= a.Right : b.Top <= a.Bottom))
                throw new InvalidDataException();
        }
        Result = new(ids, count, ids.FirstOrDefault(), grid ? "grid" : "list");
        if (titles.Length > 0) scroll = FindScroll();
    }

    AutomationElement? Named(string label) => elements.SingleOrDefault(e => Button(e) &&
        (e.Cached.Name == label || e.Cached.Name.StartsWith(label + " ", StringComparison.Ordinal)
            && e.Cached.Name.Length > label.Length + 1 && char.IsAsciiDigit(e.Cached.Name[label.Length + 1])));

    bool Pressed(string label)
    {
        var button = Named(label);
        if (button == null || !Usable(button)) throw new InvalidDataException();
        return ((TogglePattern)button.GetCurrentPattern(TogglePattern.Pattern)).Current.ToggleState == ToggleState.On;
    }

    internal override long Click(string label) => input.Click(Named(label) ?? throw new InvalidDataException());

    internal override void FocusSearch()
    {
        input.Click(search);
        Thread.Sleep(150);
        if (!search.Current.HasKeyboardFocus) throw new InvalidDataException();
    }

    internal override Box[] FirstTitles()
    {
        if (titles.Length < 2 || client.Width != 1200) throw new InvalidDataException();
        Box Patch(AutomationElement item)
        {
            var rect = item.Cached.BoundingRectangle;
            if (!Usable(item) || rect.Width < 54 || rect.Height < 14) throw new InvalidDataException();
            return new Box((int)rect.Left, (int)rect.Top, 54, (int)Math.Min(22, rect.Height));
        }
        return [Patch(titles[0]), Patch(titles[1])];
    }

    internal override void CheckAnchor()
    {
        if (titles.Length == 0) return;
        var first = titles[0];
        if (!Usable(first) || first.Cached.BoundingRectangle.Top < Body.Y ||
            first.Cached.BoundingRectangle.Bottom > client.Y + client.Height - 40 ||
            (scroll?.pattern.Current.VerticalScrollPercent ?? 0) > 0) throw new InvalidDataException();
    }

    (AutomationElement, ScrollPattern)? FindScroll()
    {
        var node = titles[0];
        for (int depth = 0; depth < 12; depth++)
        {
            node = TreeWalker.RawViewWalker.GetParent(node);
            if (node == null) break;
            if (node.TryGetCurrentPattern(ScrollPattern.Pattern, out object panel)) return (node, (ScrollPattern)panel);
        }
        if (titles.Length > 10) throw new InvalidDataException();
        return null;
    }

    internal override (int offset, int range) Geometry(Page page)
    {
        var (parent, pattern) = scroll ?? throw new InvalidDataException();
        var panel = pattern.Current;
        if (!panel.VerticallyScrollable || panel.VerticalViewSize <= 0) throw new InvalidDataException();
        int extent = (int)Math.Round(parent.Current.BoundingRectangle.Height * (100 / panel.VerticalViewSize - 1));
        return ((int)Math.Round(extent * panel.VerticalScrollPercent / 100), extent);
    }

    internal override void Top()
    {
        (scroll ?? throw new InvalidDataException()).pattern.SetScrollPercent(ScrollPattern.NoScroll, 0);
        Thread.Sleep(350);
        CheckAnchor();
    }

    internal override void Center(Page page)
    {
        (scroll ?? throw new InvalidDataException()).pattern.SetScrollPercent(ScrollPattern.NoScroll, 50);
        // Keep the pointer on the sticky column header, outside moving rows.
        input.Move(Body.X + Body.Width / 2, Body.Y + 16);
        Thread.Sleep(350);
    }

    internal override object Window()
    {
        CheckAnchor();
        // Never scroll the sidebar while observing the initial viewport.
        var viewport = new Rect(client.X, client.Y, client.Width, client.Height);
        object State(AutomationElement? control)
        {
            bool visible = control != null && !control.Cached.IsOffscreen &&
                viewport.IntersectsWith(control.Cached.BoundingRectangle);
            bool actionable = visible && control!.Cached.IsEnabled && control.TryGetClickablePoint(out var point)
                && viewport.Contains(point);
            return new { visible, actionable };
        }
        var controls = new {
            search = State(search), list = State(Named("List view")), grid = State(Named("Grid view")),
            folder = State(Named("Studio")), tag = State(Named("export")), favorites = State(Named("Favorites"))
        };
        var rows = new List<object>();
        foreach (var title in titles)
        {
            if (!Usable(title)) break;
            // Locate the row enclosing both the title and right-hand action rather
            // than counting a clipped row just because its first line is visible.
            AutomationElement row = title;
            Rect bounds;
            do
            {
                row = TreeWalker.RawViewWalker.GetParent(row) ?? throw new InvalidDataException();
                bounds = row.Current.BoundingRectangle;
            } while (bounds.IsEmpty || bounds.Width < Body.Width * 0.85);
            if (bounds.Top < Body.Y || bounds.Bottom > client.Y + client.Height - 40) break;
            var buttons = elements.Where(e => Button(e) && !e.Cached.BoundingRectangle.IsEmpty &&
                bounds.Contains(e.Cached.BoundingRectangle)).ToArray();
            var copy = buttons.Single(e => e.Cached.Name.StartsWith("Copy PH", StringComparison.Ordinal) ||
                e.Cached.Name == "Unlock the prompt library to copy private content");
            var star = buttons.Single(e => e.Cached.Name is "Favorite" or "Remove from favorites");
            rows.Add(new { id = title.Cached.Name[..7], open = Usable(title), copy = Usable(copy), favorite = Usable(star) });
        }
        if (rows.Count == 0) throw new InvalidDataException();
        return new { width = client.Width, height = client.Height, offset = Geometry(Result).offset, rows, controls };
    }
}

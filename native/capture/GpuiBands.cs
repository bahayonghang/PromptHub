// Geometry is compared in physical client coordinates. The expected page
// and the column count come from the case, never from the first two titles.
sealed partial class GpuiView
{
    static bool Overlap(Box a, Box b) =>
        a.X < Right(b) && b.X < Right(a) && a.Y < Bottom(b) && b.Y < Bottom(a);

    // Keep IDs in memory for the operator checks. Sealed replay still emits
    // just the prescribed viewport, first row, anchor and sampled region.
    internal string[][] MeasureBands(Box viewport, string[] page, bool grid, int columns, bool offset = false)
    {
        const string cell = "prompt-cell-";
        if (!Contains(client, viewport) || columns is < 1 or > 4 || (!grid && columns != 1) ||
            page.Length == 0 || page.Distinct().Count() != page.Length) throw new InvalidDataException();
        var items = nodes.Where(n => n.Id.StartsWith(cell, StringComparison.Ordinal)).ToArray();
        if (items.Select(n => n.Id).Distinct().Count() != items.Length) throw new InvalidDataException("Duplicate item");
        var bands = items.Where(n => Contains(viewport, n.Area)).GroupBy(n => n.Area.Y).OrderBy(g => g.Key)
            .Select(g => g.OrderBy(n => n.Area.X).ToArray()).ToArray();
        if (bands.Length == 0) throw new InvalidDataException("No complete item");

        FirstRow = bands[0][0].Area;
        Anchor = bands[0][0].Id[cell.Length..];
        int index = offset ? Array.IndexOf(page, Anchor) : 0;
        if (index < 0 || index % columns != 0 || (!offset && Anchor != page[0])) throw new InvalidDataException();
        // Each Grid band has eight logical units of padding at each edge.
        // A scroll offset or a missing first band must not inflate the stride.
        if (dpi == 0) throw new InvalidDataException("Missing window DPI");
        double inset = grid ? 8d * dpi / 96 : 0;
        int stride = checked(FirstRow.Height + Px(2 * inset));
        int top = FirstRow.Y;
        int previousBottom = viewport.Y;
        int gap = top - viewport.Y;
        if ((!offset && (gap < Math.Floor(inset) || gap > Math.Ceiling(inset))) ||
            gap >= stride || inset >= FirstRow.Height) throw new InvalidDataException("Incorrect first band");
        foreach (var band in bands)
        {
            // Permit a short final band only at the actual end of the page.
            if (band.Length != Math.Min(columns, page.Length - index) || band[0].Area.Y < previousBottom ||
                Math.Abs(band[0].Area.Y - top) > 2)
                throw new InvalidDataException("Incorrect band");
            int right = viewport.X;
            int? baselineY = null;
            for (int col = 0; col < band.Length; col++)
            {
                var area = band[col].Area;
                string id = page[index++];
                if (band[col].Id != cell + id || !band[col].Enabled || area.X < right ||
                    Math.Abs(area.Height - FirstRow.Height) > 1 || Math.Abs(area.X - bands[0][col].Area.X) > 1)
                    throw new InvalidDataException("Incorrect item");
                right = Right(area);
                int y = CheckParts(id, area, grid);
                baselineY ??= y;
                if (grid && y != baselineY) throw new InvalidDataException("Misaligned footer");
            }
            // Allow rounding at fractional DPI without accumulating it over
            // the next bands. A complete band must never overlap its neighbor.
            previousBottom = band.Max(n => Bottom(n.Area));
            top = band[0].Area.Y + stride;
        }
        var bottom = previousBottom;
        if (index < page.Length && bottom + stride <= Bottom(viewport) - 2)
            throw new InvalidDataException("Missing complete band");
        Region = new(viewport.X, FirstRow.Y, viewport.Width, bottom - FirstRow.Y);
        return bands.Select(band => band.Select(n => n.Id[cell.Length..]).ToArray()).ToArray();
    }

    int CheckParts(string id, Box cell, bool grid)
    {
        GpuiNode Required(string role)
        {
            string key = $"prompt-{role}-{id}";
            var matches = nodes.Where(n => n.Id == key).ToArray();
            if (matches.Length != 1 || !Contains(cell, matches[0].Area) || string.IsNullOrWhiteSpace(matches[0].Name))
                throw new InvalidDataException($"Missing or clipped {role}");
            return matches[0];
        }
        var body = Required(grid ? "card" : "row");
        if (!body.Enabled || !body.Name.StartsWith(id + " ", StringComparison.Ordinal)) throw new InvalidDataException();
        var reading = Required("reading");
        var count = Required("count");
        var favorite = Required("favorite");
        var copy = Required("copy");
        if (workbench)
        {
            // The fixed fixture puts the synthetic ID in the title. A recycled
            // cell with correct bounds but another title is not a matching hit.
            int number = int.Parse(id.AsSpan(2));
            string suffix = number % Step("ab") == 0 ? " a ab" : number % Step("a") == 0 ? " a" : " x";
            string edit = "prompt-edit-" + id, info = "prompt-show-info-" + id;
            string prefix = id + suffix + " · ";
            if (body.Kind != System.Windows.Automation.ControlType.Button ||
                !body.Name.StartsWith(prefix, StringComparison.Ordinal) ||
                !reading.Name.StartsWith(prefix, StringComparison.Ordinal) ||
                !favorite.Name.StartsWith(prefix, StringComparison.Ordinal) ||
                !copy.Name.StartsWith(prefix, StringComparison.Ordinal) ||
                nodes.Any(n => n.Id == edit || n.Id == info))
                throw new InvalidDataException("Unexpected title or action");
        }
        // Paired v3 observations still require the original action strip.
        GpuiNode[] parts = workbench ? [reading, count, favorite, copy] :
            [reading, count, favorite, Required("edit"), copy];
        if (!Contains(body.Area, reading.Area))
            throw new InvalidDataException("Unavailable action");
        for (int i = 0; i < parts.Length; i++)
        {
            for (int j = 0; j < i; j++)
                if (Overlap(parts[i].Area, parts[j].Area)) throw new InvalidDataException("Overlapping parts");
            if (i >= 2 && (!parts[i].Enabled || Overlap(body.Area, parts[i].Area) ||
                grid && (parts[i].Area.Y < Bottom(body.Area) || parts[i].Area.Y != copy.Area.Y)))
                throw new InvalidDataException("Incorrect action position");
        }
        if (grid && count.Area.Y < Bottom(body.Area)) throw new InvalidDataException("Missing footer count");
        return copy.Area.Y;
    }
}

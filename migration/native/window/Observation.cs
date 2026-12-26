enum Library { Sample, Empty, Broken }

// Text in screen order, with buttons tracked separately by role and usability.
sealed record Observation(string[] Text, bool Quit, bool Refresh, string? Focus)
{
    internal const string RefreshName = "Refresh library", QuitName = "Quit PromptHub";

    internal bool Matches(Library library, string? focus, bool refreshed = false)
    {
        if (!Quit || Refresh != (library != Library.Broken) || Focus != focus ||
            Text.Contains("Library refreshed") != refreshed) return false;

        bool empty = Text.Contains("No prompts yet");
        bool error = Text.Any(s => s.StartsWith("Could not open library", StringComparison.Ordinal));
        if (empty != (library == Library.Empty) || error != (library == Library.Broken)) return false;
        var titles = Text.Where(s => s.StartsWith("PH", StringComparison.Ordinal));
        return library switch
        {
            Library.Sample => titles.Take(3).SequenceEqual([
                "PH00001 Étude 设计", "PH00002 Étude 设计 Atlas · Pinned", "PH00003 Étude 设计 中国"]),
            Library.Empty => !titles.Any(),
            Library.Broken => !titles.Any() && Text.Any(s => s.Contains("invalid data-path config:", StringComparison.Ordinal)),
            _ => false
        };
    }
}

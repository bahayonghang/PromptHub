// No window, input, generator, credentials or application data in these checks.
static class SmokeChecks
{
    internal static void Run()
    {
        const string first = "PH00001 Étude 设计", second = "PH00002 Étude 设计 Atlas · Pinned",
            third = "PH00003 Étude 设计 中国";
        var sample = new Observation([first, second, third], Quit: true, Refresh: true, Focus: null);
        Require(sample.Matches(Library.Sample, null));
        Require(!(sample with { Text = [first, "PH00002 Étude 设计 Atlas", third] }).Matches(Library.Sample, null));
        Require(!(sample with { Text = [second, first, third] }).Matches(Library.Sample, null));
        Require(!(sample with { Text = [first, second, "PH00003"] }).Matches(Library.Sample, null));
        Require(!(sample with { Quit = false }).Matches(Library.Sample, null));
        Require(!sample.Matches(Library.Sample, "Refresh library"));
        Require(!sample.Matches(Library.Sample, null, refreshed: true));
        var result = sample with { Text = [first, second, third, "Library refreshed"] };
        Require(result.Matches(Library.Sample, null, refreshed: true));
        Require(!result.Matches(Library.Sample, null));

        var empty = sample with { Text = ["No prompts yet"], Focus = "Quit PromptHub" };
        Require(empty.Matches(Library.Empty, "Quit PromptHub"));
        Require(!(empty with { Text = ["No prompts yet", first] }).Matches(Library.Empty, "Quit PromptHub"));
        var failed = new Observation(["Could not open library", "invalid data-path config: EOF"],
            Quit: true, Refresh: false, Focus: null);
        Require(failed.Matches(Library.Broken, null));
        Require(!(failed with { Text = ["Could not open library"] }).Matches(Library.Broken, null));
        Require(!failed.Matches(Library.Empty, null));
        CheckIsolation();
    }

    static void CheckIsolation()
    {
        var sandbox = Directory.CreateTempSubdirectory("ph-window-check-");
        try
        {
            var root = sandbox.CreateSubdirectory("prompthub-native-v1-12345678");
            string data = root.CreateSubdirectory("data").FullName;
            string pointer = Path.Combine(data, "data-path.json");
            string db = Path.Combine(data, "prompthub.db");
            File.WriteAllText(pointer, "{");
            Roots.RequireBroken(root.FullName);
            File.WriteAllText(pointer, "{}");
            Reject(() => Roots.RequireBroken(root.FullName));
            File.WriteAllText(pointer, "{");
            File.WriteAllText(db, "abc");
            Reject(() => Roots.RequireBroken(root.FullName));
            File.Delete(pointer);

            // Exercise the closed-file seal, not SQLite or generator correctness.
            File.WriteAllText(Path.Combine(root.FullName, "fixture.json"), """
                {"version":1,"seed":"1735689600000","schema":8,"size":25,
                "snapshotSha256":"2bbcbafcfa2d50705873e32a50d7fb644e57da5526dccf2e81a4efeaf17069e4",
                "databaseSha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}
                """);
            Roots.ValidateSample(sandbox, root.FullName);
            Reject(() => Roots.ValidateSample(root, root.FullName));
            File.WriteAllText(db + "-wal", "pending");
            Reject(() => Roots.ValidateSample(sandbox, root.FullName));
            File.Delete(db + "-wal");
            File.AppendAllText(db, "changed");
            Reject(() => Roots.ValidateSample(sandbox, root.FullName));
        }
        finally { sandbox.Delete(recursive: true); }
    }

    static void Reject(Action action)
    {
        try { action(); }
        catch (InvalidDataException) { return; }
        throw new InvalidDataException();
    }

    static void Require(bool matches)
    {
        if (!matches) throw new InvalidDataException();
    }
}

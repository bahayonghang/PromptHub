using System.Security.Cryptography;

readonly record struct Box(int X, int Y, int Width, int Height);

// UIA may expose the next layout before it is visible. Require two distinct
// title glyph regions to move, not just a color, toolbar or footer change.
sealed class LayoutProof
{
    readonly Box[] source;
    readonly byte[][] outlines;

    internal LayoutProof(Pixels image, Box[] titles)
    {
        source = titles;
        outlines = [image.Edges(titles[0]), image.Edges(titles[1])];
    }

    internal bool Moved(Pixels image, Box[] target)
    {
        for (int i = 0; i < 2; i++)
        {
            var before = outlines[i];
            var after = image.Edges(source[i]);
            int oldInk = 0, removed = 0;
            for (int j = 0; j < before.Length; j++)
            {
                oldInk += before[j];
                if (before[j] != 0 && after[j] == 0) removed++;
            }
            if (source[i] == target[i] || oldInk < 24 || removed * 2 < oldInk ||
                image.Edges(target[i]).Count(edge => edge != 0) < 24) return false;
        }
        return true;
    }
}

// Borrow the mapped image only during readback. Never write pixels to disk.
readonly unsafe struct Pixels(nint address, int pitch, int width, int height, int left = 0, int top = 0)
{
    ReadOnlySpan<byte> Row(Box box, int dy)
    {
        int x = box.X - left, y = box.Y - top;
        if (x < 0 || y < 0 || box.Width <= 0 || box.Height <= 0 ||
            x + box.Width > width || y + box.Height > height) throw new InvalidDataException();
        return new((void*)(address + (y + dy) * pitch + x * 4), box.Width * 4);
    }

    // Detect horizontal luminance transitions across the fixed PHxxxxx prefix.
    // Local contrast excludes a uniform hover tint and ignores alpha.
    internal byte[] Edges(Box box)
    {
        byte[] edges = new byte[box.Width * box.Height];
        for (int y = 0; y < box.Height; y++)
        {
            var row = Row(box, y);
            int previous = 0;
            for (int x = 0; x < box.Width; x++)
            {
                int i = x * 4;
                int intensity = row[i] + 2 * row[i + 1] + row[i + 2];
                if (x > 0 && Math.Abs(intensity - previous) >= 320) edges[y * box.Width + x] = 1;
                previous = intensity;
            }
        }
        return edges;
    }

    internal byte[] Crop(Box box)
    {
        byte[] data = GC.AllocateUninitializedArray<byte>(box.Width * box.Height * 4);
        for (int y = 0; y < box.Height; y++) Row(box, y).CopyTo(data.AsSpan(y * box.Width * 4));
        return data;
    }

    internal byte[] Hash(Box box)
    {
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        // The fourth byte is reserved in GDI and can differ from DXGI alpha.
        Span<uint> rgb = stackalloc uint[box.Width];
        for (int y = 0; y < box.Height; y++)
        {
            var line = MemoryMarshal.Cast<byte, uint>(Row(box, y));
            for (int x = 0; x < line.Length; x++) rgb[x] = line[x] & 0xffffff;
            hash.AppendData(MemoryMarshal.AsBytes(rgb));
        }
        return hash.GetHashAndReset();
    }

    // Compare the whole committed text strip except at most two adjacent columns
    // (the blinking caret at 96 DPI). Focus rings and the result count are outside.
    internal static bool SameGlyph(byte[] image, byte[] target, int width)
    {
        int left = width, right = -1;
        for (int i = 0; i < image.Length; i++)
        {
            if (i % 4 == 3 || image[i] == target[i]) continue;
            int x = i / 4 % width;
            left = Math.Min(left, x);
            right = Math.Max(right, x);
            if (right - left > 1) return false;
        }
        return true;
    }

    internal bool Flat(Box box)
    {
        uint color = MemoryMarshal.Cast<byte, uint>(Row(box, 0))[0];
        for (int y = 0; y < box.Height; y++)
            if (MemoryMarshal.Cast<byte, uint>(Row(box, y)).ContainsAnyExcept(color)) return false;
        return true;
    }

    internal uint[] Stripe(Box box, bool rgbOnly)
    {
        uint[] rows = new uint[box.Height];
        Span<uint> rgb = stackalloc uint[rgbOnly ? box.Width : 0];
        for (int i = 0; i < rows.Length; i++)
        {
            var line = MemoryMarshal.Cast<byte, uint>(Row(box, i));
            // Exclude flat background and dividers from translation evidence.
            if (line.ContainsAnyExcept(line[0]))
            {
                HashCode hash = new();
                if (rgbOnly)
                {
                    for (int x = 0; x < line.Length; x++) rgb[x] = line[x] & 0xffffff;
                    hash.AddBytes(MemoryMarshal.AsBytes(rgb));
                }
                else hash.AddBytes(Row(box, i));
                rows[i] = (uint)hash.ToHashCode();
            }
        }
        return rows;
    }

    internal static int Motion(uint[] before, uint[] after)
    {
        int best = 0, next = 0, delta = 0;
        for (int d = -64; d <= 64; d++)
        {
            int count = 0;
            for (int y = 64; y < after.Length - 64; y++)
                if (after[y] != 0 && before[y + d] == after[y]) count++;
            if (count > best) (next, best, delta) = (best, count, d);
            else next = Math.Max(next, count);
        }
        if (best < 24 || best - next < 8) throw new InvalidDataException();
        return delta;
    }
}

using System.Security.Cryptography;

readonly record struct Box(int X, int Y, int Width, int Height);

// Only live while the DXGI staging texture is mapped. Never write pixels to disk.
readonly unsafe struct Pixels(nint address, int pitch, int width, int height)
{
    ReadOnlySpan<byte> Row(Box box, int dy)
    {
        if (box.X < 0 || box.Y < 0 || box.Width <= 0 || box.Height <= 0 ||
            box.X + box.Width > width || box.Y + box.Height > height)
            throw new InvalidDataException();
        return new((void*)(address + (box.Y + dy) * pitch + box.X * 4), box.Width * 4);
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
        for (int y = 0; y < box.Height; y++) hash.AppendData(Row(box, y));
        return hash.GetHashAndReset();
    }

    // Compare the whole committed text strip except at most two adjacent columns
    // (the blinking caret at 96 DPI). Focus rings and the result count are outside.
    internal static bool SameGlyph(byte[] image, byte[] target, int width)
    {
        int left = width, right = -1;
        for (int i = 0; i < image.Length; i++)
        {
            if (image[i] == target[i]) continue;
            int x = i / 4 % width;
            left = Math.Min(left, x);
            right = Math.Max(right, x);
            if (right - left > 1) return false;
        }
        return true;
    }

    internal uint[] Stripe(Box box)
    {
        uint[] rows = new uint[box.Height];
        for (int i = 0; i < rows.Length; i++)
        {
            var line = MemoryMarshal.Cast<byte, uint>(Row(box, i));
            // Exclude flat background and dividers from translation evidence.
            if (line.ContainsAnyExcept(line[0]))
            {
                HashCode hash = new();
                hash.AddBytes(Row(box, i));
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

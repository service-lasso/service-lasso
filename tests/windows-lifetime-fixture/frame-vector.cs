using System;

internal static class LifetimeFixtureFrameVector
{
    private static int Main()
    {
        const string expected = "534c4631010202020202020202020202020202020254ee913fb91c8979760d5835002393da25051baef3601ce8ff58dedabcc586f5070233e9bb2bc44ed6e3583d139ea12c1fc757a8463d8608c021520cd4b08631";
        byte[] key = new byte[32], invocation = new byte[16], frame = null;
        try
        {
            for (int i = 0; i < key.Length; i++) key[i] = 1;
            for (int i = 0; i < invocation.Length; i++) invocation[i] = 2;
            frame = LifetimeFixtureFrame.Create(key, invocation, 1, 42, 100);
            return BitConverter.ToString(frame).Replace("-", "").ToLowerInvariant() == expected ? 0 : 1;
        }
        finally
        {
            Array.Clear(key, 0, key.Length); Array.Clear(invocation, 0, invocation.Length);
            if (frame != null) Array.Clear(frame, 0, frame.Length);
        }
    }
}

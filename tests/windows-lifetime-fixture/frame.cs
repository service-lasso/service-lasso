using System;
using System.Security.Cryptography;
using System.Text;

// Compiled only into the temporary inspector fixture, never the shipped binary.
internal static class LifetimeFixtureFrame
{
    private static readonly byte[] LifetimeDomain = Encoding.ASCII.GetBytes("service-lasso/2746/lifetime/v1\0");
    private static readonly byte[] FrameDomain = Encoding.ASCII.GetBytes("service-lasso/2746/frame/v1\0");

    internal static byte[] Create(byte[] key, byte[] invocation, byte role, uint processId, ulong creationTime)
    {
        if (key == null || key.Length != 32 || invocation == null || invocation.Length != 16 ||
            (role != 1 && role != 2) || processId == 0 || creationTime == 0)
            throw new ArgumentException("Invalid fixture frame input.");

        byte[] lifetime = new byte[12];
        byte[] body = new byte[53];
        byte[] lifetimeTag = null;
        byte[] mac = null;
        try
        {
            for (int i = 0; i < 4; i++) lifetime[i] = (byte)(processId >> (8 * i));
            for (int i = 0; i < 8; i++) lifetime[4 + i] = (byte)(creationTime >> (8 * i));
            lifetimeTag = Mac(key, LifetimeDomain, lifetime);
            body[0] = (byte)'S'; body[1] = (byte)'L'; body[2] = (byte)'F'; body[3] = (byte)'1';
            body[4] = role;
            Buffer.BlockCopy(invocation, 0, body, 5, 16);
            Buffer.BlockCopy(lifetimeTag, 0, body, 21, 32);
            mac = Mac(key, FrameDomain, body);
            byte[] frame = new byte[85];
            Buffer.BlockCopy(body, 0, frame, 0, 53);
            Buffer.BlockCopy(mac, 0, frame, 53, 32);
            return frame;
        }
        finally
        {
            Array.Clear(lifetime, 0, lifetime.Length);
            Array.Clear(body, 0, body.Length);
            if (lifetimeTag != null) Array.Clear(lifetimeTag, 0, lifetimeTag.Length);
            if (mac != null) Array.Clear(mac, 0, mac.Length);
        }
    }

    private static byte[] Mac(byte[] key, byte[] domain, byte[] data)
    {
        byte[] input = new byte[domain.Length + data.Length];
        try
        {
            Buffer.BlockCopy(domain, 0, input, 0, domain.Length);
            Buffer.BlockCopy(data, 0, input, domain.Length, data.Length);
            using (HMACSHA256 hmac = new HMACSHA256(key)) return hmac.ComputeHash(input);
        }
        finally { Array.Clear(input, 0, input.Length); }
    }
}

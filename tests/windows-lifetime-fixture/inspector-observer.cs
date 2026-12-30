using System;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Threading;

// Included only in the temporary inspector fixture. The real query and its
// existing provisional handle are still owned by the original inspector.
internal static partial class ServiceLassoWindowsProcessInspector
{
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetHandleInformation(IntPtr handle, uint mask, uint flags);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr MapViewOfFile(IntPtr mapping, uint access, uint high, uint low, UIntPtr length);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool UnmapViewOfFile(IntPtr view);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetEvent(IntPtr handle);

    private static IntPtr fixtureSection, fixtureNotification, fixtureView;
    private static Thread fixtureThread;
    private static int fixtureOffered, fixtureDuplicate;
    private static uint fixtureProcessId;
    private static ulong fixtureCreationTime;

    private static IntPtr FixtureConsumeHandle(string name)
    {
        string value = Environment.GetEnvironmentVariable(name, EnvironmentVariableTarget.Process);
        Environment.SetEnvironmentVariable(name, null, EnvironmentVariableTarget.Process);
        ulong raw;
        if (String.IsNullOrEmpty(value) || !UInt64.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out raw) || raw == 0 || (IntPtr.Size == 4 && raw > UInt32.MaxValue)) return IntPtr.Zero;
        return new IntPtr(unchecked((long)raw));
    }

    private static void FixtureInspectorStart()
    {
        fixtureSection = FixtureConsumeHandle("SL_2746_SECTION");
        fixtureNotification = FixtureConsumeHandle("SL_2746_NOTIFY");
        if (fixtureSection == IntPtr.Zero || fixtureNotification == IntPtr.Zero) return;
        bool sectionPrivate = SetHandleInformation(fixtureSection, 1, 0);
        bool notificationPrivate = SetHandleInformation(fixtureNotification, 1, 0);
        if (!sectionPrivate || !notificationPrivate) return;
        fixtureView = MapViewOfFile(fixtureSection, 6, 0, 0, new UIntPtr(144));
    }

    private static int FixtureForcedQuery(IntPtr processHandle, IntPtr information, int informationLength, out int returnLength)
    {
        if (evidenceSubject == 100)
        {
            returnLength = information == IntPtr.Zero ? 32 : 0;
            return information == IntPtr.Zero ? 0 : unchecked((int)0x8000000D);
        }
        return NtQueryInformationProcess(processHandle, ProcessCommandLineInformation, information, informationLength, out returnLength);
    }

    // Called only after the original inspector has classified a completed
    // descendant partial-copy and found that its held handle is not exited.
    private static void FixtureInspectorObserve(IntPtr processHandle, FileTime created)
    {
        try
        {
            if (fixtureView == IntPtr.Zero) return;
            if (Interlocked.CompareExchange(ref fixtureOffered, 1, 0) != 0)
            {
                Interlocked.Exchange(ref fixtureDuplicate, 1);
                Marshal.WriteInt32(fixtureView, 140, -1);
                Marshal.WriteInt32(fixtureView, -1);
                SetEvent(fixtureNotification);
                return;
            }
            fixtureProcessId = GetProcessId(processHandle);
            fixtureCreationTime = ((ulong)created.High << 32) | created.Low;
            if (fixtureProcessId == 0 || fixtureCreationTime == 0) return;
            fixtureThread = new Thread(FixtureInspectorWorker);
            fixtureThread.IsBackground = true;
            fixtureThread.Start();
        }
        catch { /* A missing fixture observation cannot change the real decision. */ }
    }

    private static void FixtureInspectorWorker()
    {
        byte[] key = new byte[32], invocation = new byte[16], frame = null;
        bool ok = false;
        try
        {
            Marshal.Copy(IntPtr.Add(fixtureView, 4), key, 0, key.Length);
            Marshal.Copy(IntPtr.Add(fixtureView, 36), invocation, 0, invocation.Length);
            frame = LifetimeFixtureFrame.Create(key, invocation, 2, fixtureProcessId, fixtureCreationTime);
            Marshal.Copy(frame, 0, IntPtr.Add(fixtureView, 52), frame.Length);
            ok = true;
        }
        catch { ok = false; }
        finally
        {
            Array.Clear(key, 0, key.Length); Array.Clear(invocation, 0, invocation.Length);
            if (frame != null) Array.Clear(frame, 0, frame.Length);
            byte[] empty = new byte[32];
            Marshal.Copy(empty, 0, IntPtr.Add(fixtureView, 4), empty.Length);
            fixtureProcessId = 0; fixtureCreationTime = 0;
            Thread.MemoryBarrier();
            // A duplicate remains refused even if it races the worker.
            if (!ok || Marshal.ReadInt32(fixtureView) != 0) Marshal.WriteInt32(fixtureView, -1);
            else Marshal.WriteInt32(fixtureView, 1);
            SetEvent(fixtureNotification);
        }
    }

    // Called after the original decision; this extra wait is fixture timing,
    // never a claim about an uninstrumented inspection or its deadlines.
    private static void FixtureInspectorFinish()
    {
        if (fixtureThread != null && !fixtureThread.Join(1000))
        {
            Marshal.WriteInt32(fixtureView, 140, -1);
            return;
        }
        if (fixtureView != IntPtr.Zero && Interlocked.CompareExchange(ref fixtureDuplicate, 0, 0) != 0)
            Marshal.WriteInt32(fixtureView, 140, -1);
        bool closed = true;
        if (fixtureNotification != IntPtr.Zero && !CloseHandle(fixtureNotification)) closed = false;
        if (fixtureSection != IntPtr.Zero && !CloseHandle(fixtureSection)) closed = false;
        if (fixtureView != IntPtr.Zero)
        {
            if (!closed) Marshal.WriteInt32(fixtureView, 140, -1);
            if (!UnmapViewOfFile(fixtureView)) Marshal.WriteInt32(fixtureView, 140, -1);
        }
    }
}

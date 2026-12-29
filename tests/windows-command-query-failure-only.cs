// Qualification-only: record only a partial-copy exception that survives the original exit check.
using System;
using System.Diagnostics;
using System.IO;
using System.Text;

internal static partial class ServiceLassoWindowsProcessInspector
{
    private static string qualificationFailureInvocation;
    private static void ObservePartialCopyFailure(IntPtr handle)
    {
        if (failureExitCode != 38 && failureExitCode != 138) return;
        try
        {
            if (Environment.GetEnvironmentVariable("SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE") != "selected" ||
                Environment.GetEnvironmentVariable("SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED") != "1") return;
            string directory = Environment.GetEnvironmentVariable("SERVICE_LASSO_QUALIFICATION_QUERY_DIR");
            if (String.IsNullOrEmpty(directory)) return;
            StringBuilder image = new StringBuilder(32768);
            uint size = (uint)image.Capacity;
            string imageClass = QueryFullProcessImageName(handle, 0, image, ref size) ? ProbeImageClass(image.ToString()) : "unknown";
            string row = "{\"subject\":" + JsonString(evidenceSubject == 0 ? "root" : "descendant") +
                ",\"imageClass\":" + JsonString(imageClass) + ",\"query\":\"command_partial_copy\"" +
                ",\"heldHandleState\":" + JsonString(CommandQueryHeldHandleState(handle) ?? "confirmed_exited") +
                ",\"architecture\":" + JsonString(CommandQueryArchitectureRelation(handle)) + "}";
            if (qualificationFailureInvocation == null) qualificationFailureInvocation = Guid.NewGuid().ToString("N");
            File.AppendAllText(Path.Combine(directory, qualificationFailureInvocation + ".jsonl"), row + "\n", new UTF8Encoding(false));
        }
        catch { /* Qualification output must never alter the original failure. */ }
    }

    public static int RunFailureObserverSelfTest()
    {
        try
        {
            string directory = Environment.GetEnvironmentVariable("SERVICE_LASSO_QUALIFICATION_QUERY_DIR");
            if (String.IsNullOrEmpty(directory) || Directory.GetFiles(directory).Length != 0) return 2;
            int own = Process.GetCurrentProcess().Id;
            if (ReadProcessEvidence(own) == null || Directory.GetFiles(directory).Length != 0) return 3;
            IntPtr handle = OpenProcess(ProcessQueryLimitedInformation, false, own);
            if (handle == IntPtr.Zero) return 4;
            bool closed = false;
            try { evidenceSubject = 100; failureExitCode = 138; ObservePartialCopyFailure(handle); }
            finally { closed = CloseHandle(handle); }
            if (!closed) return 5;
            return Directory.GetFiles(directory).Length == 1 ? 0 : 6;
        }
        catch { return 7; }
    }
}

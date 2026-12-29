// Qualification-only wrapper compiled with a generated inspector source copy.
using System;
using System.IO;
using System.Text;

internal static partial class ServiceLassoWindowsProcessInspector
{
    // A private random file groups the sequential queries of this one helper invocation.
    private static readonly string qualificationInvocation = Guid.NewGuid().ToString("N");

    private static string ReadCommandLineForQualification(IntPtr handle)
    {
        string category = "ok";
        try { return ReadCommandLine(handle); }
        catch { category = ProbeQueryCategory(failureExitCode); throw; }
        finally
        {
            try
            {
                string scope = Environment.GetEnvironmentVariable("SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE");
                if (scope == "selected" && Environment.GetEnvironmentVariable("SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED") != "1") throw new InvalidOperationException();
                string directory = Environment.GetEnvironmentVariable("SERVICE_LASSO_QUALIFICATION_QUERY_DIR");
                if (String.IsNullOrEmpty(directory)) throw new InvalidOperationException();
                StringBuilder image = new StringBuilder(32768);
                uint size = (uint)image.Capacity;
                string imageClass = QueryFullProcessImageName(handle, 0, image, ref size) ? ProbeImageClass(image.ToString()) : "unknown";
                string row = "{\"subject\":" + JsonString(evidenceSubject == 0 ? "root" : "descendant") +
                    ",\"imageClass\":" + JsonString(imageClass) + ",\"query\":" + JsonString(category) +
                    ",\"heldHandleState\":" + JsonString(CommandQueryHeldHandleState(handle) ?? "confirmed_exited") +
                    ",\"architecture\":" + JsonString(CommandQueryArchitectureRelation(handle)) + "}";
                File.AppendAllText(Path.Combine(directory, qualificationInvocation + ".jsonl"), row + "\n", new UTF8Encoding(false));
            }
            catch { /* Qualification observation must never alter admission. */ }
        }
    }
}

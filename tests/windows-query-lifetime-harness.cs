using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading.Tasks;

// Compiled together with the unchanged inspector source only for this fixture.
internal static partial class ServiceLassoWindowsProcessInspector
{
    internal static IntPtr OpenFixtureQueryHandle(int ownedChildId)
    {
        return OpenProcess(ProcessQueryLimitedInformation, false, ownedChildId);
    }

    internal static bool CloseFixtureQueryHandle(IntPtr handle)
    {
        return CloseHandle(handle);
    }

    internal static string QueryFixtureCommand(IntPtr handle)
    {
        failureExitCode = 1;
        commandPartialCopyReceipt = null;
        try
        {
            string result = ReadCommandLine(handle);
            return String.IsNullOrEmpty(result) ? "empty" : "success";
        }
        catch (InvalidOperationException)
        {
            if (failureExitCode != 38) return "refused";
            foreach (string held in new string[] { "still_active_or_259", "exit_query_failed" })
            {
                foreach (string arch in new string[] { "same", "cross", "unknown" })
                {
                    string canonical = "{\"CommandQueryHeldHandleState\":\"" + held + "\",\"CommandQueryArchitectureRelation\":\"" + arch + "\"}";
                    if (commandPartialCopyReceipt == canonical) return "partial_copy:" + held + ":" + arch;
                }
            }
            return "partial_copy:receipt_unobserved";
        }
        catch
        {
            return "refused";
        }
    }
}

internal static class FixtureLifetimeDriver
{
    public static int Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "--owned-child")
        {
            Console.WriteLine("ready");
            Console.Out.Flush();
            Console.ReadLine();
            return 0;
        }
        Process child = null;
        IntPtr queryHandle = IntPtr.Zero;
        string live = "unobserved";
        string exited = "unobserved";
        bool observed = false;
        bool cleanup = true;
        try
        {
            ProcessStartInfo info = new ProcessStartInfo(Process.GetCurrentProcess().MainModule.FileName, "--owned-child");
            info.UseShellExecute = false;
            info.CreateNoWindow = true;
            info.RedirectStandardInput = true;
            info.RedirectStandardOutput = true;
            child = Process.Start(info);
            if (child == null) throw new InvalidOperationException();
            Task<string> ready = child.StandardOutput.ReadLineAsync();
            if (!ready.Wait(5000) || ready.Result != "ready" || child.HasExited) throw new InvalidOperationException();
            queryHandle = ServiceLassoWindowsProcessInspector.OpenFixtureQueryHandle(child.Id);
            if (queryHandle == IntPtr.Zero) throw new InvalidOperationException();
            live = ServiceLassoWindowsProcessInspector.QueryFixtureCommand(queryHandle);
            child.StandardInput.WriteLine("exit");
            child.StandardInput.Flush();
            if (!child.WaitForExit(5000)) throw new InvalidOperationException();
            exited = ServiceLassoWindowsProcessInspector.QueryFixtureCommand(queryHandle);
            observed = live == "success" && exited != "empty";
        }
        catch { observed = false; }
        finally
        {
            if (queryHandle != IntPtr.Zero)
            {
                try { if (!ServiceLassoWindowsProcessInspector.CloseFixtureQueryHandle(queryHandle)) cleanup = false; }
                catch { cleanup = false; }
            }
            if (child != null)
            {
                try
                {
                    if (!child.HasExited) child.Kill();
                    if (!child.WaitForExit(5000)) cleanup = false;
                }
                catch { cleanup = false; }
                finally { try { child.Dispose(); } catch { cleanup = false; } }
            }
        }
        Console.WriteLine("live=" + live + ";exited=" + exited + ";cleanup=" + (cleanup ? "success" : "failure"));
        return observed && cleanup ? 0 : 1;
    }
}

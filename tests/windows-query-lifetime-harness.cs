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
        try
        {
            string result = ReadCommandLine(handle);
            return String.IsNullOrEmpty(result) ? "empty" : "success";
        }
        catch (InvalidOperationException)
        {
            return failureExitCode == 38 ? "partial_copy" : "refused";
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
            string live = ServiceLassoWindowsProcessInspector.QueryFixtureCommand(queryHandle);
            child.StandardInput.WriteLine("exit");
            child.StandardInput.Flush();
            if (!child.WaitForExit(5000)) throw new InvalidOperationException();
            string exited = ServiceLassoWindowsProcessInspector.QueryFixtureCommand(queryHandle);
            if (live != "success" || exited == "empty") throw new InvalidOperationException();
            Console.WriteLine("live=" + live + ";exited=" + exited);
            return 0;
        }
        catch
        {
            Console.Error.WriteLine("fixture_observation_failed");
            return 1;
        }
        finally
        {
            if (queryHandle != IntPtr.Zero) ServiceLassoWindowsProcessInspector.CloseFixtureQueryHandle(queryHandle);
            if (child != null)
            {
                try { if (!child.HasExited) { child.Kill(); child.WaitForExit(5000); } } catch { }
                child.Dispose();
            }
        }
    }
}

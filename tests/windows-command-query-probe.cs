// Qualification-only partial class. It calls production ReadCommandLine unchanged.
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

internal static partial class ServiceLassoWindowsProcessInspector
{
    private static string ProbeImageClass(string path)
    {
        string name = Path.GetFileName(path);
        if (String.Equals(name, "node.exe", StringComparison.OrdinalIgnoreCase)) return "target_node";
        if (String.Equals(name, "conhost.exe", StringComparison.OrdinalIgnoreCase) ||
            String.Equals(name, "OpenConsole.exe", StringComparison.OrdinalIgnoreCase)) return "console_host";
        if (String.Equals(name, "windows-managed-launcher-native.exe", StringComparison.OrdinalIgnoreCase)) return "managed_launcher";
        return "other";
    }
    private static string ProbeQueryCategory(int code)
    {
        switch (code % 100)
        {
            case 25: return "command_size";
            case 26: return "command_query";
            case 27: return "command_bounds";
            case 28: return "command_empty";
            case 32: return "command_denied";
            case 33: return "command_length_changed";
            case 34: return "command_unsupported";
            case 35: return "command_native_failure";
            case 36: return "command_result_length";
            case 37: return "command_buffer_small";
            case 38: return "command_partial_copy";
            case 39: return "command_terminating";
            case 40: return "command_unsuccessful";
            case 41: return "command_buffer_overflow";
            default: return "other_failure";
        }
    }
    private static string ProbeOne(int processId, string subject)
    {
        string imageClass = "unknown", category = "not_opened", held = "unknown", architecture = "unknown";
        IntPtr processHandle = OpenProcess(ProcessQueryLimitedInformation, false, processId);
        if (processHandle != IntPtr.Zero)
        {
            try
            {
                if (GetProcessId(processHandle) != processId) throw new InvalidOperationException();
                StringBuilder image = new StringBuilder(32768);
                uint size = (uint)image.Capacity;
                if (!QueryFullProcessImageName(processHandle, 0, image, ref size)) throw new Win32Exception();
                imageClass = ProbeImageClass(image.ToString());
                evidenceSubject = subject == "root" ? 0 : 100;
                try { ReadCommandLine(processHandle); category = "ok"; }
                catch { category = ProbeQueryCategory(failureExitCode); }
                // These observations refer only to this still-held query handle.
                held = CommandQueryHeldHandleState(processHandle) ?? "confirmed_exited";
                architecture = CommandQueryArchitectureRelation(processHandle);
            }
            catch { category = "identity_unavailable"; }
            finally { if (!CloseHandle(processHandle)) throw new InvalidOperationException("Probe handle close failed."); }
        }
        return "{\"subject\":" + JsonString(subject) + ",\"imageClass\":" + JsonString(imageClass) +
            ",\"query\":" + JsonString(category) + ",\"heldHandleState\":" + JsonString(held) +
            ",\"architecture\":" + JsonString(architecture) + "}";
    }
    public static int RunQualificationProbe(int root)
    {
        List<SnapshotRow> descendants = SelectDescendants(root, ReadProcessSnapshot());
        if (descendants.Count > 64) return 2;
        List<string> rows = new List<string>();
        rows.Add(ProbeOne(root, "root"));
        foreach (SnapshotRow child in descendants) rows.Add(ProbeOne(child.ProcessId, "descendant"));
        Console.WriteLine("{\"qualificationOnly\":true,\"rows\":[" + String.Join(",", rows.ToArray()) + "]}");
        return 0;
    }
}
internal static class ServiceLassoCommandQueryProbe
{
    public static int Main(string[] args)
    {
        int root;
        if (args.Length != 1 || !Int32.TryParse(args[0], out root) || root <= 0) return 2;
        try { return ServiceLassoWindowsProcessInspector.RunQualificationProbe(root); }
        catch { return 3; }
    }
}

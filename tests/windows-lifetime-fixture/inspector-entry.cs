using System;

internal static partial class ServiceLassoWindowsProcessInspector
{
    public static int Main(string[] args)
    {
        if (args.Length < 7 || args[0] != "--fixture-transport" || args[3] != "0" || args[4] != "0" ||
            (args[5] != "--fixture-forced" && args[5] != "--fixture-natural")) return 2;
        try { FixtureInspectorStart(args[1], args[2]); } catch { }
        if (args[5] == "--fixture-forced") testCommandLineQuery = FixtureForcedQuery;
        string[] original = new string[args.Length - 6];
        Array.Copy(args, 6, original, 0, original.Length);
        try { return FixtureOriginalMain(original); }
        finally
        {
            testCommandLineQuery = null;
            try { FixtureInspectorFinish(args[5] == "--fixture-forced"); } catch { }
        }
    }
}

using System;

internal static partial class ServiceLassoWindowsProcessInspector
{
    public static int Main(string[] args)
    {
        if (args.Length < 5 || args[0] != "--fixture-transport" ||
            (args[3] != "--fixture-forced" && args[3] != "--fixture-natural")) return 2;
        try { FixtureInspectorStart(args[1], args[2]); } catch { }
        if (args[3] == "--fixture-forced") testCommandLineQuery = FixtureForcedQuery;
        string[] original = new string[args.Length - 4];
        Array.Copy(args, 4, original, 0, original.Length);
        try { return FixtureOriginalMain(original); }
        finally
        {
            testCommandLineQuery = null;
            try { FixtureInspectorFinish(args[3] == "--fixture-forced"); } catch { }
        }
    }
}

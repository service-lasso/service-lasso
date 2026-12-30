using System;

internal static partial class ServiceLassoWindowsProcessInspector
{
    public static int Main(string[] args)
    {
        try { FixtureInspectorStart(); } catch { }
        testCommandLineQuery = FixtureForcedQuery;
        try { return FixtureOriginalMain(args); }
        finally
        {
            testCommandLineQuery = null;
            try { FixtureInspectorFinish(); } catch { }
        }
    }
}

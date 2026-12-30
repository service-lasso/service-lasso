#ifndef SERVICE_LASSO_LIFETIME_FIXTURE_BOOTSTRAP_CONTROL_H
#define SERVICE_LASSO_LIFETIME_FIXTURE_BOOTSTRAP_CONTROL_H

/* A separate fixture-only child observes OS inheritance. This deliberately
 * calls the bootstrap's original PrepareBootstrapStdio/ReleaseBootstrapStdio. */
static int FixtureWhitelistControl(ConptyControl *control, const wchar_t *target) {
  wchar_t command[32768];
  PROCESS_INFORMATION process;
  DWORD code = 1, waitResult;
  BOOL created;
  ZeroMemory(&process, sizeof(process));
  if (!fixtureSection || !fixtureNotification || !fixtureWorker) return 1;
  if (!PrepareBootstrapStdio(control, 0)) { ReleaseBootstrapStdio(control); return 1; }
  if (control->standardHandleCount != 3 ||
      _snwprintf_s(command, _countof(command), _TRUNCATE, L"\"%s\" --handle-control %llu %llu", target,
        (unsigned long long)(ULONG_PTR)fixtureSection, (unsigned long long)(ULONG_PTR)fixtureNotification) < 0) {
    ReleaseBootstrapStdio(control);
    return 1;
  }
  created = CreateProcessW(target, command, NULL, NULL, TRUE, EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
    NULL, NULL, &control->standardStartup.StartupInfo, &process);
  ReleaseBootstrapStdio(control);
  SecureZeroMemory(command, sizeof(command));
  if (!created) return 1;
  waitResult = WaitForSingleObject(process.hProcess, 5000);
  if (waitResult != WAIT_OBJECT_0) WaitForSingleObject(process.hProcess, INFINITE);
  if (waitResult != WAIT_OBJECT_0 || !GetExitCodeProcess(process.hProcess, &code)) code = 1;
  if (!CloseHandle(process.hThread)) code = 1;
  if (!CloseHandle(process.hProcess)) code = 1;
  return code == 0 && !control->releaseFailed && !control->allocationReleaseFailed ? 0 : 1;
}
#endif

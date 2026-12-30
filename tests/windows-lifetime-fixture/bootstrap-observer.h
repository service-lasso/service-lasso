#ifndef SERVICE_LASSO_LIFETIME_FIXTURE_BOOTSTRAP_OBSERVER_H
#define SERVICE_LASSO_LIFETIME_FIXTURE_BOOTSTRAP_OBSERVER_H

/* Fixture-only inherited section layout: state(4), key(32), invocation(16), frame(85).
 * The parent owns another mapping of this section and the notification event. */
#include "frame.h"
#include <stdlib.h>

static HANDLE fixtureSection, fixtureNotification, fixtureLocalEvent, fixtureWorker;
static unsigned char *fixtureView;
static volatile LONG fixtureOffered;
static DWORD fixtureProcessId;
static FILETIME fixtureCreationTime;

static HANDLE FixtureConsumeHandle(const wchar_t *name) {
  wchar_t value[32], *end = NULL;
  unsigned long long number;
  int valid;
  DWORD count = GetEnvironmentVariableW(name, value, (DWORD)_countof(value));
  SetEnvironmentVariableW(name, NULL);
  if (!count || count >= _countof(value)) return NULL;
  number = _wcstoui64(value, &end, 10);
  valid = number != 0 && end && *end == L'\0';
  SecureZeroMemory(value, sizeof(value));
  if (!valid) return NULL;
  return (HANDLE)(ULONG_PTR)number;
}

static DWORD WINAPI FixtureBootstrapWorker(void *unused) {
  unsigned char frame[85] = {0};
  int ok = 0;
  (void)unused;
  if (WaitForSingleObject(fixtureLocalEvent, 5000) == WAIT_OBJECT_0 && fixtureView) {
    ok = FixtureFrame(fixtureView + 4, fixtureView + 36, 1, fixtureProcessId, &fixtureCreationTime, frame);
    if (ok) memcpy(fixtureView + 52, frame, sizeof(frame));
    SecureZeroMemory(fixtureView + 4, 32);
    InterlockedExchange((volatile LONG *)fixtureView, ok ? 1 : -1);
    SetEvent(fixtureNotification);
  }
  SecureZeroMemory(frame, sizeof(frame));
  SecureZeroMemory(&fixtureCreationTime, sizeof(fixtureCreationTime));
  fixtureProcessId = 0;
  return 0;
}

static void FixtureBootstrapStart(void) {
  BOOL sectionPrivate, notificationPrivate;
  fixtureSection = FixtureConsumeHandle(L"SL_2746_SECTION");
  fixtureNotification = FixtureConsumeHandle(L"SL_2746_NOTIFY");
  if (!fixtureSection || !fixtureNotification) return;
  sectionPrivate = SetHandleInformation(fixtureSection, HANDLE_FLAG_INHERIT, 0);
  notificationPrivate = SetHandleInformation(fixtureNotification, HANDLE_FLAG_INHERIT, 0);
  if (!sectionPrivate || !notificationPrivate) return;
  fixtureView = (unsigned char *)MapViewOfFile(fixtureSection, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 137);
  if (!fixtureView) return;
  fixtureLocalEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
  if (!fixtureLocalEvent) return;
  fixtureWorker = CreateThread(NULL, 0, FixtureBootstrapWorker, NULL, 0, NULL);
}

/* Called after the original successful CreateProcessW, with its existing handle. */
static void FixtureBootstrapObserve(HANDLE process) {
  FILETIME created, exited, kernel, user;
  DWORD processId;
  if (!fixtureWorker || !process || InterlockedCompareExchange(&fixtureOffered, 1, 0) != 0) return;
  processId = GetProcessId(process);
  if (!processId || !GetProcessTimes(process, &created, &exited, &kernel, &user)) return;
  fixtureProcessId = processId;
  fixtureCreationTime = created;
  SetEvent(fixtureLocalEvent);
}

/* Never wait for the observer or change the original bootstrap result. */
static void FixtureBootstrapFinish(void) {
  if (fixtureWorker && WaitForSingleObject(fixtureWorker, 0) != WAIT_OBJECT_0) return;
  if (fixtureView) { SecureZeroMemory(fixtureView + 4, 32); UnmapViewOfFile(fixtureView); }
  if (fixtureWorker) CloseHandle(fixtureWorker);
  if (fixtureLocalEvent) CloseHandle(fixtureLocalEvent);
  if (fixtureNotification) CloseHandle(fixtureNotification);
  if (fixtureSection) CloseHandle(fixtureSection);
}
#endif

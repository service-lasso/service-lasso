#ifndef SERVICE_LASSO_LIFETIME_FIXTURE_BOOTSTRAP_OBSERVER_H
#define SERVICE_LASSO_LIFETIME_FIXTURE_BOOTSTRAP_OBSERVER_H

/* Fixture-only inherited section layout: state(4), key(32), invocation(16), frame(85), padding(3), refusal(4).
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
    /* Only the separate slow-observer control selects this mode. The original
     * bootstrap never waits on this fixture-owned worker. */
    if (fixtureView[137] == 1) Sleep(30000);
    ok = FixtureFrame(fixtureView + 4, fixtureView + 36, 1, fixtureProcessId, &fixtureCreationTime, frame);
    if (ok) memcpy(fixtureView + 52, frame, sizeof(frame));
    SecureZeroMemory(fixtureView + 4, 32);
    if (!ok || InterlockedCompareExchange((volatile LONG *)fixtureView, 1, 0) != 0)
      InterlockedExchange((volatile LONG *)fixtureView, -1);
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
  fixtureView = (unsigned char *)MapViewOfFile(fixtureSection, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 144);
  if (!fixtureView) return;
  fixtureLocalEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
  if (!fixtureLocalEvent) return;
  fixtureWorker = CreateThread(NULL, 0, FixtureBootstrapWorker, NULL, 0, NULL);
}

/* Called after the original successful CreateProcessW, with its existing handle. */
static void FixtureBootstrapObserve(HANDLE process) {
  FILETIME created, exited, kernel, user;
  DWORD processId;
  if (!fixtureWorker || !process) return;
  if (InterlockedCompareExchange(&fixtureOffered, 1, 0) != 0) {
    InterlockedExchange((volatile LONG *)(fixtureView + 140), -1);
    InterlockedExchange((volatile LONG *)fixtureView, -1);
    SetEvent(fixtureNotification);
    return;
  }
  processId = GetProcessId(process);
  if (!processId || !GetProcessTimes(process, &created, &exited, &kernel, &user)) return;
  fixtureProcessId = processId;
  fixtureCreationTime = created;
  SetEvent(fixtureLocalEvent);
}

/* Never wait for the observer or change the original bootstrap result. */
static void FixtureBootstrapFinish(void) {
  int ok = 1;
  if (fixtureWorker && WaitForSingleObject(fixtureWorker, 0) != WAIT_OBJECT_0) {
    if (fixtureView) InterlockedExchange((volatile LONG *)(fixtureView + 140), -1);
    return;
  }
  if (fixtureWorker && !CloseHandle(fixtureWorker)) ok = 0;
  if (fixtureLocalEvent && !CloseHandle(fixtureLocalEvent)) ok = 0;
  if (fixtureNotification && !CloseHandle(fixtureNotification)) ok = 0;
  if (fixtureSection && !CloseHandle(fixtureSection)) ok = 0;
  if (fixtureView) {
    SecureZeroMemory(fixtureView + 4, 32);
    if (!ok) InterlockedExchange((volatile LONG *)(fixtureView + 140), -1);
    if (!UnmapViewOfFile(fixtureView)) InterlockedExchange((volatile LONG *)(fixtureView + 140), -1);
  }
}
#endif

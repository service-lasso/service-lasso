#ifndef SERVICE_LASSO_LIFETIME_FIXTURE_BOOTSTRAP_OBSERVER_H
#define SERVICE_LASSO_LIFETIME_FIXTURE_BOOTSTRAP_OBSERVER_H

/* Fixture-only inherited section layout: state(4), key(32), invocation(16), frame(85), padding(3), refusal(4), padding(4), canary acknowledgement(4).
 * The parent owns another mapping of this section and the notification event. */
#include "frame.h"
#include <stdlib.h>

static HANDLE fixtureSection, fixtureNotification, fixtureLocalEvent, fixtureWorker;
static HANDLE fixtureCanaryRead, fixtureCanaryWrite;
static unsigned char *fixtureView;
static volatile LONG fixtureOffered;
static DWORD fixtureProcessId;
static FILETIME fixtureCreationTime;
static HANDLE fixtureProcessHandle;
static int fixtureCanariesUsed;

static HANDLE FixtureConsumeHandle(const wchar_t *value) {
  wchar_t *end = NULL;
  unsigned long long number;
  if (!value || !*value) return NULL;
  number = _wcstoui64(value, &end, 10);
  if (!number || !end || *end != L'\0') return NULL;
  return (HANDLE)(ULONG_PTR)number;
}

static DWORD WINAPI FixtureBootstrapWorker(void *unused) {
  unsigned char frame[85] = {0};
  int ok = 0;
  (void)unused;
  if (WaitForSingleObject(fixtureLocalEvent, 5000) == WAIT_OBJECT_0 && fixtureView) {
    if (fixtureCanariesUsed) {
      ULONGLONG deadline = GetTickCount64() + 5000;
      FILETIME created, exited, kernel, user;
      SetEvent(fixtureNotification); /* Parent may inspect the closed canaries. */
      while (InterlockedCompareExchange((volatile LONG *)(fixtureView + 148), 0, 0) == 0 && GetTickCount64() < deadline) Sleep(1);
      if (InterlockedCompareExchange((volatile LONG *)(fixtureView + 148), 0, 0) != 1 ||
          WaitForSingleObject(fixtureProcessHandle, 0) != WAIT_TIMEOUT || GetProcessId(fixtureProcessHandle) != fixtureProcessId ||
          !GetProcessTimes(fixtureProcessHandle, &created, &exited, &kernel, &user) ||
          created.dwLowDateTime != fixtureCreationTime.dwLowDateTime || created.dwHighDateTime != fixtureCreationTime.dwHighDateTime) goto finished;
    }
    /* Only the separate slow-observer control selects this mode. The original
     * bootstrap never waits on this fixture-owned worker. */
    if (fixtureView[137] == 1) Sleep(500);
    ok = FixtureFrame(fixtureView + 4, fixtureView + 36, 1, fixtureProcessId, &fixtureCreationTime, frame);
finished:
    if (ok) memcpy(fixtureView + 52, frame, sizeof(frame));
    SecureZeroMemory(fixtureView + 4, 32);
    if (!ok || InterlockedCompareExchange((volatile LONG *)fixtureView, 1, 0) != 0)
      InterlockedExchange((volatile LONG *)fixtureView, -1);
    SetEvent(fixtureNotification);
  }
  SecureZeroMemory(frame, sizeof(frame));
  SecureZeroMemory(&fixtureCreationTime, sizeof(fixtureCreationTime));
  fixtureProcessId = 0;
  fixtureProcessHandle = NULL;
  return 0;
}

static void FixtureBootstrapStart(const wchar_t *section, const wchar_t *notification, const wchar_t *canaryRead, const wchar_t *canaryWrite) {
  BOOL sectionPrivate, notificationPrivate;
  DWORD sectionFlags = 0, notificationFlags = 0, readFlags = 0, writeFlags = 0;
  fixtureSection = FixtureConsumeHandle(section);
  fixtureNotification = FixtureConsumeHandle(notification);
  fixtureCanaryRead = FixtureConsumeHandle(canaryRead);
  fixtureCanaryWrite = FixtureConsumeHandle(canaryWrite);
  if (!fixtureSection || !fixtureNotification) return;
  sectionPrivate = SetHandleInformation(fixtureSection, HANDLE_FLAG_INHERIT, 0);
  notificationPrivate = SetHandleInformation(fixtureNotification, HANDLE_FLAG_INHERIT, 0);
  if (fixtureCanaryRead && !SetHandleInformation(fixtureCanaryRead, HANDLE_FLAG_INHERIT, 0)) return;
  if (fixtureCanaryWrite && !SetHandleInformation(fixtureCanaryWrite, HANDLE_FLAG_INHERIT, 0)) return;
  if (!!fixtureCanaryRead != !!fixtureCanaryWrite || !sectionPrivate || !notificationPrivate ||
      !GetHandleInformation(fixtureSection, &sectionFlags) || !GetHandleInformation(fixtureNotification, &notificationFlags) ||
      (sectionFlags & HANDLE_FLAG_INHERIT) || (notificationFlags & HANDLE_FLAG_INHERIT) ||
      (fixtureCanaryRead && (!GetHandleInformation(fixtureCanaryRead, &readFlags) || (readFlags & HANDLE_FLAG_INHERIT))) ||
      (fixtureCanaryWrite && (!GetHandleInformation(fixtureCanaryWrite, &writeFlags) || (writeFlags & HANDLE_FLAG_INHERIT)))) return;
  fixtureView = (unsigned char *)MapViewOfFile(fixtureSection, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 152);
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
  if (fixtureCanaryRead || fixtureCanaryWrite) {
    int canaryOkay = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
    if (fixtureCanaryRead && !CloseHandle(fixtureCanaryRead)) canaryOkay = 0;
    if (fixtureCanaryWrite && !CloseHandle(fixtureCanaryWrite)) canaryOkay = 0;
    fixtureCanaryRead = NULL; fixtureCanaryWrite = NULL;
    if (!canaryOkay) { InterlockedExchange((volatile LONG *)(fixtureView + 140), -1); return; }
    fixtureCanariesUsed = 1;
  }
  fixtureProcessId = processId;
  fixtureCreationTime = created;
  fixtureProcessHandle = process;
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
  if (fixtureCanaryRead && !CloseHandle(fixtureCanaryRead)) ok = 0;
  if (fixtureCanaryWrite && !CloseHandle(fixtureCanaryWrite)) ok = 0;
  if (fixtureNotification && !CloseHandle(fixtureNotification)) ok = 0;
  if (fixtureSection && !CloseHandle(fixtureSection)) ok = 0;
  if (fixtureView) {
    SecureZeroMemory(fixtureView + 4, 32);
    if (!ok) InterlockedExchange((volatile LONG *)(fixtureView + 140), -1);
    if (!UnmapViewOfFile(fixtureView)) InterlockedExchange((volatile LONG *)(fixtureView + 140), -1);
  }
}
#endif

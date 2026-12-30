#define UNICODE
#define _UNICODE
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <wincrypt.h>
#include <stdio.h>
#include <wchar.h>
#include <stdlib.h>
#include <string.h>
#include "frame.h"

/* This parent owns only its two created fixture processes and their channels. */
typedef struct FixtureChannel {
  HANDLE section;
  HANDLE notification;
  unsigned char *view;
} FixtureChannel;

static int ChannelCreate(FixtureChannel *channel, const unsigned char key[32], const unsigned char invocation[16]) {
  SECURITY_ATTRIBUTES security = { sizeof(SECURITY_ATTRIBUTES), NULL, TRUE };
  channel->section = CreateFileMappingW(INVALID_HANDLE_VALUE, &security, PAGE_READWRITE, 0, 152, NULL);
  if (!channel->section) return 0;
  channel->view = (unsigned char *)MapViewOfFile(channel->section, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 152);
  if (!channel->view) return 0;
  channel->notification = CreateEventW(&security, TRUE, FALSE, NULL);
  if (!channel->notification) return 0;
  SecureZeroMemory(channel->view, 152);
  memcpy(channel->view + 4, key, 32);
  memcpy(channel->view + 36, invocation, 16);
  return 1;
}

static int ChannelClose(FixtureChannel *channel) {
  int ok = 1;
  if (channel->view) {
    SecureZeroMemory(channel->view, 152);
    if (!UnmapViewOfFile(channel->view)) ok = 0;
    channel->view = NULL;
  }
  if (channel->notification && !CloseHandle(channel->notification)) ok = 0;
  if (channel->section && !CloseHandle(channel->section)) ok = 0;
  channel->notification = NULL; channel->section = NULL;
  return ok;
}

static int WriteGate(const wchar_t *path, const char *token) {
  HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
  DWORD written = 0;
  int ok;
  if (file == INVALID_HANDLE_VALUE) return 0;
  ok = WriteFile(file, token, (DWORD)strlen(token), &written, NULL) && written == strlen(token);
  if (!CloseHandle(file)) ok = 0;
  return ok;
}

static int JsonPath(const wchar_t *source, char *destination, size_t capacity) {
  size_t i;
  for (i = 0; source[i]; i++) {
    if (i + 1 >= capacity || source[i] < 32 || source[i] > 126 || source[i] == L'"') return 0;
    destination[i] = source[i] == L'\\' ? '/' : (char)source[i];
  }
  destination[i] = 0;
  return i != 0;
}

static int ConfigurePayload(const wchar_t *workspace, const wchar_t *release, const wchar_t *bound,
    const wchar_t *next, const wchar_t *ack, const wchar_t *target) {
  static const char *token1 = "1111111111111111111111111111111111111111111111111111111111111111";
  static const char *token2 = "2222222222222222222222222222222222222222222222222222222222222222";
  static const char *token3 = "3333333333333333333333333333333333333333333333333333333333333333";
  static const char *token4 = "4444444444444444444444444444444444444444444444444444444444444444";
  char work[4096], releaseJson[4096], boundJson[4096], nextJson[4096], ackJson[4096], targetJson[4096];
  char json[24576], *encoded = NULL;
  DWORD length = 0;
  int ok = 0;
  if (!JsonPath(workspace, work, sizeof(work)) || !JsonPath(release, releaseJson, sizeof(releaseJson)) ||
      !JsonPath(bound, boundJson, sizeof(boundJson)) || !JsonPath(next, nextJson, sizeof(nextJson)) ||
      !JsonPath(ack, ackJson, sizeof(ackJson)) || !JsonPath(target, targetJson, sizeof(targetJson))) return 0;
  if (sprintf_s(json, sizeof(json), "{\"executable\":\"%s\",\"args\":[\"--target-control\"],\"workingDirectory\":\"%s\",\"ackPath\":\"%s\",\"filesBoundPath\":\"%s\",\"continuePath\":\"%s\",\"releaseToken\":\"%s\",\"filesBoundToken\":\"%s\",\"continueToken\":\"%s\",\"ackToken\":\"%s\",\"approvedFiles\":[],\"executableBindingIndex\":-1,\"requireExecutableBinding\":false,\"argumentBindings\":[],\"targetEnvironmentOverrides\":[],\"postResumeDelayMilliseconds\":0}", targetJson, work, ackJson, boundJson, nextJson, token1, token2, token3, token4) < 0) return 0;
  if (!CryptBinaryToStringA((BYTE *)json, (DWORD)strlen(json), CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF, NULL, &length) || !length) goto done;
  encoded = (char *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, length);
  if (!encoded || !CryptBinaryToStringA((BYTE *)json, (DWORD)strlen(json), CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF, encoded, &length)) goto done;
  if (!SetEnvironmentVariableA("SERVICE_LASSO_MANAGED_LAUNCH_PAYLOAD", encoded) ||
      !SetEnvironmentVariableW(L"SERVICE_LASSO_MANAGED_LAUNCH_GATE", release) ||
      !SetEnvironmentVariableA("SERVICE_LASSO_MANAGED_LAUNCH_PROGRESS_TOKEN", "5555555555555555555555555555555555555555555555555555555555555555")) goto done;
  ok = 1;
done:
  SecureZeroMemory(json, sizeof(json));
  if (encoded) { SecureZeroMemory(encoded, length); HeapFree(GetProcessHeap(), 0, encoded); }
  return ok;
}

static void ClearPayload(void) {
  SetEnvironmentVariableW(L"SERVICE_LASSO_MANAGED_LAUNCH_PAYLOAD", NULL);
  SetEnvironmentVariableW(L"SERVICE_LASSO_MANAGED_LAUNCH_GATE", NULL);
  SetEnvironmentVariableW(L"SERVICE_LASSO_MANAGED_LAUNCH_PROGRESS_TOKEN", NULL);
}

static int Launch(const wchar_t *program, const wchar_t *arguments, FixtureChannel *channel, HANDLE nullFile,
    HANDLE canaryRead, HANDLE canaryWrite, PROCESS_INFORMATION *process) {
  STARTUPINFOEXW startup;
  HANDLE allowed[5] = { channel->section, channel->notification, nullFile, canaryRead, canaryWrite };
  SIZE_T allowedBytes = canaryRead && canaryWrite ? sizeof(allowed) : 3 * sizeof(HANDLE);
  SIZE_T bytes = 0;
  wchar_t command[32768];
  BOOL created = FALSE;
  ZeroMemory(&startup, sizeof(startup));
  ZeroMemory(process, sizeof(*process));
  if (!!canaryRead != !!canaryWrite || _snwprintf_s(command, _countof(command), _TRUNCATE, L"\"%s\" --fixture-transport %llu %llu %llu %llu %s", program,
      (unsigned long long)(ULONG_PTR)channel->section, (unsigned long long)(ULONG_PTR)channel->notification,
      (unsigned long long)(ULONG_PTR)canaryRead, (unsigned long long)(ULONG_PTR)canaryWrite, arguments) < 0) return 0;
  InitializeProcThreadAttributeList(NULL, 1, 0, &bytes);
  if (!bytes) goto done;
  startup.lpAttributeList = (LPPROC_THREAD_ATTRIBUTE_LIST)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, bytes);
  if (!startup.lpAttributeList || !InitializeProcThreadAttributeList(startup.lpAttributeList, 1, 0, &bytes)) goto done;
  if (!UpdateProcThreadAttribute(startup.lpAttributeList, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, allowed, allowedBytes, NULL, NULL)) goto initialized;
  startup.StartupInfo.cb = sizeof(startup);
  startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
  startup.StartupInfo.hStdInput = nullFile; startup.StartupInfo.hStdOutput = nullFile; startup.StartupInfo.hStdError = nullFile;
  created = CreateProcessW(program, command, NULL, NULL, TRUE, EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW, NULL, NULL, &startup.StartupInfo, process);
initialized:
  DeleteProcThreadAttributeList(startup.lpAttributeList);
done:
  if (startup.lpAttributeList) HeapFree(GetProcessHeap(), 0, startup.lpAttributeList);
  SecureZeroMemory(command, sizeof(command));
  return created != FALSE;
}

static int Equal(const unsigned char *left, const unsigned char *right, size_t count) {
  unsigned char difference = 0;
  size_t i;
  for (i = 0; i < count; i++) difference |= left[i] ^ right[i];
  return difference == 0;
}

static int FrameValid(const unsigned char *frame, unsigned char role, const unsigned char key[32], const unsigned char invocation[16]) {
  static const unsigned char domain[] = "service-lasso/2746/frame/v1";
  unsigned char mac[32] = {0};
  int ok = 0;
  if (!Equal(frame, (const unsigned char *)"SLF1", 4) || frame[4] != role || !Equal(frame + 5, invocation, 16)) goto done;
  if (!FixtureHmac(key, domain, sizeof(domain), frame, 53, mac)) goto done;
  ok = Equal(mac, frame + 53, 32);
done:
  SecureZeroMemory(mac, sizeof(mac));
  return ok;
}

static int ClassifyPair(const unsigned char *left, size_t leftLength, int leftCount,
    const unsigned char *right, size_t rightLength, int rightCount,
    const unsigned char key[32], const unsigned char invocation[16], int complete, int timely, int custody, int cleanup) {
  if (!left || !right || leftLength != 85 || rightLength != 85 || leftCount != 1 || rightCount != 1 ||
      !complete || !timely || !custody || !cleanup) return 0;
  return FrameValid(left, 1, key, invocation) && FrameValid(right, 2, key, invocation) && Equal(left + 21, right + 21, 32);
}

/* Synthetic controls exercise the same native classifier as the real pair.
 * Fixed values here are test inputs, never data from an observed process. */
static int NativeClassifierControls(void) {
  unsigned char key[32], invocation[16], left[85] = {0}, right[85] = {0}, other[85] = {0};
  FILETIME first = {100, 0}, reused = {101, 0};
  HANDLE missing = NULL;
  int ok = 0;
  memset(key, 1, sizeof(key)); memset(invocation, 2, sizeof(invocation));
  if (!FixtureFrame(key, invocation, 1, 42, &first, left) ||
      !FixtureFrame(key, invocation, 2, 42, &first, right) ||
      !FixtureFrame(key, invocation, 2, 42, &reused, other)) goto done;
#define PAIR(a, al, ac, b, bl, bc, complete, timely, custody, cleanup) \
  ClassifyPair(a, al, ac, b, bl, bc, key, invocation, complete, timely, custody, cleanup)
  if (!PAIR(left,85,1,right,85,1,1,1,1,1)) goto done;
  if (PAIR(left,85,1,other,85,1,1,1,1,1) || PAIR(left,85,1,right,84,1,1,1,1,1) ||
      PAIR(left,85,1,right,85,2,1,1,1,1) || PAIR(left,85,0,right,85,1,1,1,1,1) ||
      PAIR(left,85,1,right,85,1,0,1,1,1) || PAIR(left,85,1,right,85,1,1,0,1,1) ||
      PAIR(left,85,1,right,85,1,1,1,0,1) || PAIR(left,85,1,right,85,1,1,1,1,0)) goto done;
  right[5] ^= 1;
  if (PAIR(left,85,1,right,85,1,1,1,1,1)) goto done;
  right[5] ^= 1; right[84] ^= 1;
  if (PAIR(left,85,1,right,85,1,1,1,1,1)) goto done;
  missing = CreateEventW(NULL, TRUE, FALSE, NULL);
  if (!missing || WaitForSingleObject(missing, 0) != WAIT_TIMEOUT) goto done;
  ok = 1;
done:
  if (missing && !CloseHandle(missing)) ok = 0;
  SecureZeroMemory(key, sizeof(key)); SecureZeroMemory(invocation, sizeof(invocation));
  SecureZeroMemory(left, sizeof(left)); SecureZeroMemory(right, sizeof(right)); SecureZeroMemory(other, sizeof(other));
  return ok;
#undef PAIR
}

static int WaitOwned(HANDLE process, DWORD timeout) {
  return WaitForSingleObject(process, timeout) == WAIT_OBJECT_0;
}

int wmain(int argc, wchar_t **argv) {
  static const char *releaseToken = "1111111111111111111111111111111111111111111111111111111111111111";
  static const char *continueToken = "3333333333333333333333333333333333333333333333333333333333333333";
  unsigned char key[32] = {0}, invocation[16] = {0}, naturalKey[32] = {0}, naturalInvocation[16] = {0}, controlKey[32] = {0}, controlInvocation[16] = {0}, slowKey[32] = {0}, slowInvocation[16] = {0};
  FixtureChannel bootstrap = {0}, inspector = {0}, naturalBootstrap = {0}, natural = {0}, control = {0}, slow = {0};
  PROCESS_INFORMATION launch = {0}, query = {0}, naturalLaunch = {0}, naturalProcess = {0}, controlProcess = {0}, slowProcess = {0};
  SECURITY_ATTRIBUTES security = { sizeof(SECURITY_ATTRIBUTES), NULL, TRUE };
  HANDLE nullFile = INVALID_HANDLE_VALUE;
  HANDLE parentRead = NULL, parentWrite = NULL, childRead = NULL, childWrite = NULL;
  wchar_t workspace[MAX_PATH] = {0}, release[MAX_PATH] = {0}, bound[MAX_PATH] = {0}, next[MAX_PATH] = {0}, ack[MAX_PATH] = {0}, target[MAX_PATH] = {0};
  wchar_t launchCommand[32768] = {0}, queryCommand[32768] = {0}, controlCommand[32768] = {0};
  DWORD code = 0, tempLength;
  int observed = 0, naturalMatch = 0, cleanup = 1, custodyKnown = 1, workspaceCreated = 0, releaseWritten = 0, phase = 0;
  if (argc == 2 && wcscmp(argv[1], L"--target-control") == 0) {
    wchar_t value[2];
    SetLastError(0);
    if (GetEnvironmentVariableW(L"SL_2746_SECTION", value, _countof(value)) != 0 || GetLastError() != ERROR_ENVVAR_NOT_FOUND) return 1;
    SetLastError(0);
    if (GetEnvironmentVariableW(L"SL_2746_NOTIFY", value, _countof(value)) != 0 || GetLastError() != ERROR_ENVVAR_NOT_FOUND) return 1;
    /* Fixture target only: keep the original child live while the deliberately
     * late observer completes and can be joined without changing its wait. */
    Sleep(2000);
    return 0;
  }
  if (argc == 4 && wcscmp(argv[1], L"--handle-control") == 0) {
    wchar_t *firstEnd = NULL, *secondEnd = NULL;
    unsigned long long first = _wcstoui64(argv[2], &firstEnd, 10), second = _wcstoui64(argv[3], &secondEnd, 10);
    DWORD flags;
    if (!first || !second || !firstEnd || *firstEnd || !secondEnd || *secondEnd) return 1;
    SetLastError(0);
    if (GetHandleInformation((HANDLE)(ULONG_PTR)first, &flags) || GetLastError() != ERROR_INVALID_HANDLE) return 1;
    SetLastError(0);
    if (GetHandleInformation((HANDLE)(ULONG_PTR)second, &flags) || GetLastError() != ERROR_INVALID_HANDLE) return 1;
    return 0;
  }
  if (argc != 3 || !NativeClassifierControls()) goto done;
  phase = 1; /* acquisition */
  tempLength = GetTempPathW(_countof(workspace), workspace);
  if (!tempLength || tempLength >= _countof(workspace) || !GetTempFileNameW(workspace, L"s46", 0, release)) goto done;
  if (!DeleteFileW(release) || !CreateDirectoryW(release, NULL)) goto done;
  if (wcscpy_s(workspace, _countof(workspace), release)) goto done;
  workspaceCreated = 1;
  if (_snwprintf_s(release, _countof(release), _TRUNCATE, L"%s\\release", workspace) < 0 ||
      _snwprintf_s(bound, _countof(bound), _TRUNCATE, L"%s\\bound", workspace) < 0 ||
      _snwprintf_s(next, _countof(next), _TRUNCATE, L"%s\\continue", workspace) < 0 ||
      _snwprintf_s(ack, _countof(ack), _TRUNCATE, L"%s\\ack", workspace) < 0 ||
      !GetModuleFileNameW(NULL, target, _countof(target))) goto done;
  if (BCryptGenRandom(NULL, key, sizeof(key), BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0 ||
      BCryptGenRandom(NULL, invocation, sizeof(invocation), BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0 ||
      BCryptGenRandom(NULL, naturalKey, sizeof(naturalKey), BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0 ||
      BCryptGenRandom(NULL, naturalInvocation, sizeof(naturalInvocation), BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0 ||
      BCryptGenRandom(NULL, controlKey, sizeof(controlKey), BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0 ||
      BCryptGenRandom(NULL, controlInvocation, sizeof(controlInvocation), BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0 ||
      BCryptGenRandom(NULL, slowKey, sizeof(slowKey), BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0 ||
      BCryptGenRandom(NULL, slowInvocation, sizeof(slowInvocation), BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0) goto done;
  if (!ChannelCreate(&bootstrap, key, invocation) || !ChannelCreate(&inspector, key, invocation) ||
      !ChannelCreate(&naturalBootstrap, naturalKey, naturalInvocation) || !ChannelCreate(&natural, naturalKey, naturalInvocation) ||
      !ChannelCreate(&control, controlKey, controlInvocation) || !ChannelCreate(&slow, slowKey, slowInvocation)) goto done;
  phase = 2; /* whitelist control */
  nullFile = CreateFileW(L"NUL", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &security, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
  if (nullFile == INVALID_HANDLE_VALUE || _snwprintf_s(controlCommand, _countof(controlCommand), _TRUNCATE,
      L"--fixture-whitelist-control \"%s\"", target) < 0 ||
      !Launch(argv[1], controlCommand, &control, nullFile, NULL, NULL, &controlProcess)) goto done;
  if (!WaitOwned(controlProcess.hProcess, 5000) || !GetExitCodeProcess(controlProcess.hProcess, &code) || code != 0) goto done;
  phase = 3; /* late-observer control */
  /* With a deliberately stalled observer, the original launch and target must
   * finish within the same bound while the observation remains unavailable. */
  slow.view[137] = 1;
  if (!WriteGate(release, releaseToken) || !WriteGate(next, continueToken) ||
      !ConfigurePayload(workspace, release, bound, next, ack, target) ||
      !Launch(argv[1], L"", &slow, nullFile, NULL, NULL, &slowProcess)) goto done;
  ClearPayload();
  if (WaitForSingleObject(slow.notification, 50) != WAIT_TIMEOUT) goto done;
  if (!WaitOwned(slowProcess.hProcess, 10000) || !GetExitCodeProcess(slowProcess.hProcess, &code) || code != 0 ||
      *((volatile LONG *)(slow.view + 140)) != 0 || *((volatile LONG *)slow.view) != 1 ||
      WaitForSingleObject(slow.notification, 0) != WAIT_OBJECT_0 ||
      GetFileAttributesW(ack) == INVALID_FILE_ATTRIBUTES || GetFileAttributesW(bound) == INVALID_FILE_ATTRIBUTES) goto done;
  if (!DeleteFileW(release) || !DeleteFileW(next) || !DeleteFileW(bound) || !DeleteFileW(ack)) goto done;
  phase = 4; /* unforced inspection */
  /* The natural query is a separate launch, key and attempt. It never installs
   * the forced query hook, and missing or late observation remains unavailable. */
  if (!WriteGate(next, continueToken) || !ConfigurePayload(workspace, release, bound, next, ack, target) ||
      !Launch(argv[1], L"", &naturalBootstrap, nullFile, NULL, NULL, &naturalLaunch)) goto done;
  ClearPayload();
  if (WaitForSingleObject(naturalBootstrap.notification, 5000) != WAIT_OBJECT_0 || *((volatile LONG *)naturalBootstrap.view) != 1) goto done;
  if (_snwprintf_s(queryCommand, _countof(queryCommand), _TRUNCATE, L"--fixture-natural %lu --include-descendants", naturalLaunch.dwProcessId) < 0 ||
      !Launch(argv[2], queryCommand, &natural, nullFile, NULL, NULL, &naturalProcess)) goto done;
  if (!WaitOwned(naturalProcess.hProcess, 5000) || !GetExitCodeProcess(naturalProcess.hProcess, &code) ||
      (code != 0 && code != 138) || *((volatile LONG *)(natural.view + 140)) != 0) goto done;
  if (code == 138 && WaitForSingleObject(natural.notification, 0) == WAIT_OBJECT_0 && *((volatile LONG *)natural.view) == 1)
    naturalMatch = ClassifyPair(naturalBootstrap.view + 52, 85, 1, natural.view + 52, 85, 1, naturalKey, naturalInvocation, 1, 1, 1, 1);
  if (!WriteGate(release, releaseToken) || !WaitOwned(naturalLaunch.hProcess, 10000) ||
      !GetExitCodeProcess(naturalLaunch.hProcess, &code) || code != 0 || *((volatile LONG *)(naturalBootstrap.view + 140)) != 0 ||
      GetFileAttributesW(ack) == INVALID_FILE_ATTRIBUTES || GetFileAttributesW(bound) == INVALID_FILE_ATTRIBUTES ||
      !DeleteFileW(release) || !DeleteFileW(next) || !DeleteFileW(bound) || !DeleteFileW(ack)) goto done;
  phase = 5; /* instrumented forced inspection */
  if (!WriteGate(next, continueToken) || !ConfigurePayload(workspace, release, bound, next, ack, target)) goto done;
  if (!CreatePipe(&parentRead, &childWrite, &security, 0) || !CreatePipe(&childRead, &parentWrite, &security, 0) ||
      !SetHandleInformation(parentRead, HANDLE_FLAG_INHERIT, 0) || !SetHandleInformation(parentWrite, HANDLE_FLAG_INHERIT, 0) ||
      !Launch(argv[1], L"", &bootstrap, nullFile, childRead, childWrite, &launch)) goto done;
  if (!CloseHandle(childRead)) cleanup = 0;
  childRead = NULL;
  if (!CloseHandle(childWrite)) cleanup = 0;
  childWrite = NULL;
  if (!cleanup) goto done;
  ClearPayload();
  /* The actual writer must publish without any mapped parent reader. The
   * independent mapping is restored only after the completion notification. */
  if (!UnmapViewOfFile(bootstrap.view)) { bootstrap.view = NULL; cleanup = 0; goto done; }
  bootstrap.view = NULL;
  if (WaitForSingleObject(bootstrap.notification, 5000) != WAIT_OBJECT_0) goto done;
  bootstrap.view = (unsigned char *)MapViewOfFile(bootstrap.section, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 152);
  if (!bootstrap.view || *((volatile LONG *)bootstrap.view) != 0) goto done;
  {
    DWORD available = 0, written = 0;
    char byte = 0;
    if (WaitForSingleObject(launch.hProcess, 0) != WAIT_TIMEOUT ||
        PeekNamedPipe(parentRead, NULL, 0, NULL, &available, NULL) || GetLastError() != ERROR_BROKEN_PIPE ||
        WriteFile(parentWrite, &byte, 1, &written, NULL) || GetLastError() != ERROR_BROKEN_PIPE) goto done;
  }
  if (!ResetEvent(bootstrap.notification)) goto done;
  InterlockedExchange((volatile LONG *)(bootstrap.view + 148), 1);
  if (WaitForSingleObject(bootstrap.notification, 5000) != WAIT_OBJECT_0 || *((volatile LONG *)bootstrap.view) != 1) goto done;
  if (_snwprintf_s(queryCommand, _countof(queryCommand), _TRUNCATE, L"--fixture-forced %lu --include-descendants", launch.dwProcessId) < 0 ||
      !Launch(argv[2], queryCommand, &inspector, nullFile, NULL, NULL, &query)) goto done;
  if (!WaitOwned(query.hProcess, 5000) || !GetExitCodeProcess(query.hProcess, &code) || code != 138 ||
      WaitForSingleObject(inspector.notification, 0) != WAIT_OBJECT_0 || *((volatile LONG *)inspector.view) != 1) goto done;
  observed = ClassifyPair(bootstrap.view + 52, 85, 1, inspector.view + 52, 85, 1, key, invocation, 1, 1, 1, 1);
done:
  ClearPayload();
  if (workspaceCreated && release[0]) releaseWritten = WriteGate(release, releaseToken);
  if (controlProcess.hProcess && !WaitOwned(controlProcess.hProcess, 0)) custodyKnown = 0;
  if (slowProcess.hProcess && !WaitOwned(slowProcess.hProcess, 0)) custodyKnown = 0;
  if (naturalProcess.hProcess && !WaitOwned(naturalProcess.hProcess, 0)) custodyKnown = 0;
  if (naturalLaunch.hProcess && !WaitOwned(naturalLaunch.hProcess, 0)) custodyKnown = 0;
  if (query.hProcess && !WaitOwned(query.hProcess, 0)) custodyKnown = 0;
  if (launch.hProcess) {
    if (!WaitOwned(launch.hProcess, 60000)) custodyKnown = 0;
    else if (!GetExitCodeProcess(launch.hProcess, &code) || code != 0 ||
        GetFileAttributesW(ack) == INVALID_FILE_ATTRIBUTES || GetFileAttributesW(bound) == INVALID_FILE_ATTRIBUTES) observed = 0;
  }
  if (observed && (*((volatile LONG *)bootstrap.view) != 1 || *((volatile LONG *)inspector.view) != 1 ||
      *((volatile LONG *)(bootstrap.view + 140)) != 0 || *((volatile LONG *)(inspector.view + 140)) != 0)) observed = 0;
  if (!custodyKnown) {
    /* Leave unresolved ownership to the isolated runner's scope. Do not
     * erase the private workspace or claim closure for a live process. */
    printf("forced=unavailable;phase=%d;cleanup=uncertain\n", phase);
    return 1;
  }
  if (launch.hThread && !CloseHandle(launch.hThread)) cleanup = 0;
  if (launch.hProcess && !CloseHandle(launch.hProcess)) cleanup = 0;
  if (query.hThread && !CloseHandle(query.hThread)) cleanup = 0;
  if (query.hProcess && !CloseHandle(query.hProcess)) cleanup = 0;
  if (controlProcess.hThread && !CloseHandle(controlProcess.hThread)) cleanup = 0;
  if (controlProcess.hProcess && !CloseHandle(controlProcess.hProcess)) cleanup = 0;
  if (naturalProcess.hThread && !CloseHandle(naturalProcess.hThread)) cleanup = 0;
  if (naturalProcess.hProcess && !CloseHandle(naturalProcess.hProcess)) cleanup = 0;
  if (naturalLaunch.hThread && !CloseHandle(naturalLaunch.hThread)) cleanup = 0;
  if (naturalLaunch.hProcess && !CloseHandle(naturalLaunch.hProcess)) cleanup = 0;
  if (slowProcess.hThread && !CloseHandle(slowProcess.hThread)) cleanup = 0;
  if (slowProcess.hProcess && !CloseHandle(slowProcess.hProcess)) cleanup = 0;
  if (nullFile != INVALID_HANDLE_VALUE && !CloseHandle(nullFile)) cleanup = 0;
  if (parentRead && !CloseHandle(parentRead)) cleanup = 0;
  if (parentWrite && !CloseHandle(parentWrite)) cleanup = 0;
  if (childRead && !CloseHandle(childRead)) cleanup = 0;
  if (childWrite && !CloseHandle(childWrite)) cleanup = 0;
  if (!ChannelClose(&bootstrap)) cleanup = 0;
  if (!ChannelClose(&inspector)) cleanup = 0;
  if (!ChannelClose(&natural)) cleanup = 0;
  if (!ChannelClose(&naturalBootstrap)) cleanup = 0;
  if (!ChannelClose(&control)) cleanup = 0;
  if (!ChannelClose(&slow)) cleanup = 0;
  if (workspaceCreated) {
    if (releaseWritten && !DeleteFileW(release)) cleanup = 0;
    if (next[0] && !DeleteFileW(next) && GetLastError() != ERROR_FILE_NOT_FOUND) cleanup = 0;
    if (bound[0] && !DeleteFileW(bound) && GetLastError() != ERROR_FILE_NOT_FOUND) cleanup = 0;
    if (ack[0] && !DeleteFileW(ack) && GetLastError() != ERROR_FILE_NOT_FOUND) cleanup = 0;
    if (!RemoveDirectoryW(workspace)) cleanup = 0;
  }
  SecureZeroMemory(key, sizeof(key)); SecureZeroMemory(invocation, sizeof(invocation));
  SecureZeroMemory(naturalKey, sizeof(naturalKey)); SecureZeroMemory(naturalInvocation, sizeof(naturalInvocation));
  SecureZeroMemory(controlKey, sizeof(controlKey)); SecureZeroMemory(controlInvocation, sizeof(controlInvocation));
  SecureZeroMemory(slowKey, sizeof(slowKey)); SecureZeroMemory(slowInvocation, sizeof(slowInvocation));
  SecureZeroMemory(launchCommand, sizeof(launchCommand)); SecureZeroMemory(queryCommand, sizeof(queryCommand)); SecureZeroMemory(controlCommand, sizeof(controlCommand));
  if (!cleanup || !releaseWritten) observed = 0;
  if (!observed) printf("forced=unavailable;phase=%d;cleanup=%s\n", phase, cleanup ? "complete" : "uncertain");
  else if (naturalMatch) puts("forced=match;natural=match;whitelist=passed;live_canaries=passed;descendant_environment=passed;slow=unavailable;cleanup=success");
  else puts("forced=match;natural=unavailable;whitelist=passed;live_canaries=passed;descendant_environment=passed;slow=unavailable;cleanup=success");
  return observed ? 0 : 1;
}

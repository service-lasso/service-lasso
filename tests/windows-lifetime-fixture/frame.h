#ifndef SERVICE_LASSO_LIFETIME_FIXTURE_FRAME_H
#define SERVICE_LASSO_LIFETIME_FIXTURE_FRAME_H

/* Included only in a generated temporary bootstrap; links Windows bcrypt. */
#include <windows.h>
#include <bcrypt.h>
#include <string.h>

static int FixtureHmac(const unsigned char key[32], const unsigned char *domain,
    ULONG domainLength, const unsigned char *data, ULONG dataLength, unsigned char output[32]) {
  BCRYPT_ALG_HANDLE algorithm = NULL;
  BCRYPT_HASH_HANDLE hash = NULL;
  unsigned char *object = NULL;
  DWORD objectLength = 0, resultLength = 0;
  int ok = 0;
  if (BCryptOpenAlgorithmProvider(&algorithm, BCRYPT_SHA256_ALGORITHM, NULL, BCRYPT_ALG_HANDLE_HMAC_FLAG) < 0) goto done;
  if (BCryptGetProperty(algorithm, BCRYPT_OBJECT_LENGTH, (PUCHAR)&objectLength, sizeof(objectLength), &resultLength, 0) < 0 || resultLength != sizeof(objectLength) || objectLength == 0) goto done;
  object = (unsigned char *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, objectLength);
  if (!object) goto done;
  if (BCryptCreateHash(algorithm, &hash, object, objectLength, (PUCHAR)key, 32, 0) < 0) goto done;
  if (BCryptHashData(hash, (PUCHAR)domain, domainLength, 0) < 0 || BCryptHashData(hash, (PUCHAR)data, dataLength, 0) < 0) goto done;
  if (BCryptFinishHash(hash, output, 32, 0) < 0) goto done;
  ok = 1;
done:
  if (hash) BCryptDestroyHash(hash);
  if (object) { SecureZeroMemory(object, objectLength); HeapFree(GetProcessHeap(), 0, object); }
  if (algorithm) BCryptCloseAlgorithmProvider(algorithm, 0);
  if (!ok) SecureZeroMemory(output, 32);
  return ok;
}

static int FixtureFrame(const unsigned char key[32], const unsigned char invocation[16],
    unsigned char role, DWORD processId, const FILETIME *created, unsigned char frame[85]) {
  static const unsigned char lifetimeDomain[] = "service-lasso/2746/lifetime/v1";
  static const unsigned char frameDomain[] = "service-lasso/2746/frame/v1";
  unsigned char lifetime[12] = {0};
  unsigned char tag[32] = {0};
  unsigned long long timeValue;
  unsigned int i;
  int ok = 0;
  if (!frame) return 0;
  SecureZeroMemory(frame, 85);
  if (!key || !invocation || !created || (role != 1 && role != 2) || !processId) goto done;
  timeValue = ((unsigned long long)created->dwHighDateTime << 32) | created->dwLowDateTime;
  if (!timeValue) goto done;
  for (i = 0; i < 4; i++) lifetime[i] = (unsigned char)(processId >> (8 * i));
  for (i = 0; i < 8; i++) lifetime[4 + i] = (unsigned char)(timeValue >> (8 * i));
  if (!FixtureHmac(key, lifetimeDomain, sizeof(lifetimeDomain), lifetime, sizeof(lifetime), tag)) goto done;
  memcpy(frame, "SLF1", 4);
  frame[4] = role;
  memcpy(frame + 5, invocation, 16);
  memcpy(frame + 21, tag, 32);
  if (!FixtureHmac(key, frameDomain, sizeof(frameDomain), frame, 53, frame + 53)) goto done;
  ok = 1;
done:
  SecureZeroMemory(lifetime, sizeof(lifetime));
  SecureZeroMemory(tag, sizeof(tag));
  if (!ok) SecureZeroMemory(frame, 85);
  return ok;
}
#endif

#include "system.h"
#include <stdlib.h>
enum { MOST = 16 };
static void (*all_work)(int rank);
static int started;

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
static HANDLE threads[MOST];
static SRWLOCK lock = SRWLOCK_INIT;
static CONDITION_VARIABLE changed = CONDITION_VARIABLE_INIT;
void system_tell(int *is_done) { AcquireSRWLockExclusive(&lock), *is_done = 1, WakeAllConditionVariable(&changed), ReleaseSRWLockExclusive(&lock); }
void system_wait_for(int *is_done)
{
    AcquireSRWLockExclusive(&lock);
    while (!*is_done) SleepConditionVariableSRW(&changed, &lock, INFINITE, 0);
    ReleaseSRWLockExclusive(&lock);
}

const unsigned char *system_map(const char *path, uint64_t *size)
{
    LARGE_INTEGER long_size;
    HANDLE file = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (file == INVALID_HANDLE_VALUE) return 0;
    HANDLE map = GetFileSizeEx(file, &long_size) ? CreateFileMappingA(file, 0, PAGE_READONLY, 0, 0, 0) : 0;
    const unsigned char *bytes = map ? MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0) : 0;
    if (map) CloseHandle(map);
    CloseHandle(file);
    *size = bytes ? (uint64_t)long_size.QuadPart : 0;
    return bytes;
}
void system_read_now(const unsigned char *from, uint64_t bytes)
{
    WIN32_MEMORY_RANGE_ENTRY range = {(void *)from, bytes};
    PrefetchVirtualMemory(GetCurrentProcess(), 1, &range, 0);
}
int system_open(const char *path, intptr_t *file)
{
    HANDLE found = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    *file = (intptr_t)found;
    return found != INVALID_HANDLE_VALUE;
}
int system_read(intptr_t file, uint64_t place, void *to, uint32_t bytes)
{
    OVERLAPPED at = {.Offset = (DWORD)place, .OffsetHigh = (DWORD)(place >> 32)};
    DWORD done;
    return ReadFile((HANDLE)file, to, bytes, &done, &at) && done == bytes;
}
static DWORD WINAPI begin(void *rank) { all_work((int)(intptr_t)rank); return 0; }
void system_start(int count, void (*work)(int rank))
{
    all_work = work, started = count < MOST ? count : MOST;
    for (int k = 0; k < started; k++) if (!(threads[k] = CreateThread(0, 0, begin, (void *)(intptr_t)k, 0, 0))) exit(1);
}
void system_wait(void) { for (int k = 0; k < started; k++) WaitForSingleObject(threads[k], INFINITE), CloseHandle(threads[k]); }
double system_seconds(void)
{
    LARGE_INTEGER now, each;
    QueryPerformanceCounter(&now), QueryPerformanceFrequency(&each);
    return (double)now.QuadPart / (double)each.QuadPart;
}
#else
#include <fcntl.h>
#include <pthread.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
static pthread_t threads[MOST];
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
void system_tell(int *is_done) { pthread_mutex_lock(&lock), *is_done = 1, pthread_cond_broadcast(&changed), pthread_mutex_unlock(&lock); }
void system_wait_for(int *is_done)
{
    pthread_mutex_lock(&lock);
    while (!*is_done) pthread_cond_wait(&changed, &lock);
    pthread_mutex_unlock(&lock);
}

const unsigned char *system_map(const char *path, uint64_t *size)
{
    struct stat about;
    int file = open(path, O_RDONLY);
    if (file < 0) return 0;
    void *bytes = fstat(file, &about) ? MAP_FAILED : mmap(0, about.st_size, PROT_READ, MAP_PRIVATE, file, 0);
    close(file);
    if (bytes == MAP_FAILED) return 0;
    *size = about.st_size;
    return bytes;
}
void system_read_now(const unsigned char *from, uint64_t bytes)
{
    uintptr_t page = sysconf(_SC_PAGESIZE), start = (uintptr_t)from / page * page;
    madvise((void *)start, (uintptr_t)from + bytes - start, MADV_POPULATE_READ);
}
int system_open(const char *path, intptr_t *file) { return (*file = open(path, O_RDONLY)) >= 0; }
int system_read(intptr_t file, uint64_t place, void *to, uint32_t bytes) { return pread((int)file, to, bytes, (off_t)place) == (ssize_t)bytes; }
static void *begin(void *rank) { all_work((int)(intptr_t)rank); return 0; }
void system_start(int count, void (*work)(int rank))
{
    all_work = work, started = count < MOST ? count : MOST;
    for (int k = 0; k < started; k++) if (pthread_create(threads + k, 0, begin, (void *)(intptr_t)k)) exit(1);
}
void system_wait(void) { for (int k = 0; k < started; k++) pthread_join(threads[k], 0); }
double system_seconds(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
#endif

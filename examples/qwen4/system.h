// What this software asks of the system, on Linux and on Windows.
#pragma once
#include <stdint.h>

// The bytes of a whole file, which the system reads when they are used. 0 when it cannot.
const unsigned char *system_map(const char *path, uint64_t *size);
// Has the system read these bytes of a mapped file now.
void system_read_now(const unsigned char *from, uint64_t bytes);
// Opens a file to read some of its bytes. Both give 0 when it fails.
int system_open(const char *path, intptr_t *file);
int system_read(intptr_t file, uint64_t place, void *to, uint32_t bytes);
// Does `work` in `count` threads at the same time, each with its rank. Waits for all of them.
void system_start(int count, void (*work)(int rank)), system_wait(void);
// Sets `is_done` from any thread, and stops this thread until another one has set it.
void system_tell(int *is_done), system_wait_for(int *is_done);
double system_seconds(void);

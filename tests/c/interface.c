// What software compiled with this major version relies on. Lines can be added here, and none can change before the next
// major version (ADR 0051).
#include "trognon.h"

#define IS(name, ...) _Static_assert(_Generic(&name, __VA_ARGS__: 1, default: 0), #name " changed")
typedef trognon_let let;

IS(trognon_begin, trognon_program *(*)(void));
IS(trognon_end, trognon_error (*)(trognon_program *));
IS(trognon_free_program, void (*)(trognon_program *));
IS(trognon_source_location, void (*)(const char *, int, int));
IS(trognon_same, let (*)(let));
IS(trognon_number, let (*)(double));
IS(trognon_add_, let (*)(let, let));
IS(trognon_subtract_, let (*)(let, let));
IS(trognon_multiply_, let (*)(let, let));
IS(trognon_divide_, let (*)(let, let));
IS(trognon_less_, let (*)(let, let));
IS(trognon_equal_, let (*)(let, let));
IS(trognon_exp_, let (*)(let));
IS(trognon_log_, let (*)(let));
IS(trognon_sin_, let (*)(let));
IS(trognon_cos_, let (*)(let));
IS(trognon_floor_, let (*)(let));
IS(trognon_if_, let (*)(let, let, let));
IS(trognon_in_, let (*)(let));
IS(trognon_size_of, let (*)(let));
IS(trognon_at_most_, let (*)(uint32_t));
IS(trognon_runs, let (*)(void));
IS(trognon_before_, let (*)(let, let));
IS(trognon_next, void (*)(let, let));
IS(trognon_last, let (*)(let));
IS(trognon_at_, let (*)(let, int, const let *));
IS(trognon_for_all_, let (*)(let, int, const let *));
IS(trognon_replace_, let (*)(let, let, int, const let *));
IS(trognon_given_, let (*)(trognon_set, int, const let *));
IS(trognon_constant_, let (*)(trognon_set, const void *, int, const let *));
IS(trognon_new_run, trognon_run *(*)(trognon_program *));
IS(trognon_read_from, void (*)(trognon_run *, let, const void *));
IS(trognon_write_to_, void (*)(trognon_run *, let, trognon_set, void *));
IS(trognon_start, trognon_error (*)(trognon_run *));
IS(trognon_callback_when_done, void (*)(trognon_run *, void (*)(trognon_error, void *), void *));
IS(trognon_free_run, void (*)(trognon_run *));
IS(trognon_open_device, trognon_device *(*)(int));
IS(trognon_free_device, void (*)(trognon_device *));
IS(trognon_limit_memory, void (*)(trognon_device *, uint64_t));
IS(trognon_copy, let (*)(let, trognon_device *));
IS(trognon_with_dependencies, let (*)(let));
IS(trognon_write_kernels_cache, void (*)(const char *));
IS(trognon_add_kernel, trognon_error (*)(const char *));
IS(trognon_callback_for_logs, void (*)(trognon_log_level, void (*)(trognon_log_level, const char *, void *), void *));

#define HAS(name, value) _Static_assert(name == value, #name " changed")
HAS(TROGNON_NO_ERROR, 0);
HAS(TROGNON_WRONG_PROGRAM, 1);
HAS(TROGNON_NOT_GIVEN, 2);
HAS(TROGNON_OUTSIDE, 3);
HAS(TROGNON_NO_ROOM, 4);
HAS(TROGNON_REAL_4, 0);
HAS(TROGNON_REAL_8, 1);
HAS(TROGNON_REAL_16, 2);
HAS(TROGNON_REAL_32, 3);
HAS(TROGNON_NATURAL, 4);
HAS(TROGNON_BFLOAT_16, 5);
HAS(TROGNON_WARNING, 1);
HAS(TROGNON_INFORMATION, 2);
HAS(TROGNON_DEBUG, 3);

// How the values go from the software to the library.
HAS(sizeof(trognon_let), sizeof(void *));
HAS(offsetof(trognon_let, step), 0);
HAS(sizeof(trognon_error), 2 * sizeof(void *));
HAS(offsetof(trognon_error, code), 0);
HAS(offsetof(trognon_error, message), sizeof(void *));
HAS(sizeof(trognon_set), 4);
HAS(sizeof(trognon_error_code), 4);
HAS(sizeof(trognon_log_level), 4);

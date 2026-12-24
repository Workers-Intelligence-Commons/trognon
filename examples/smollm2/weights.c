#include "weights.h"
#include "smollm2.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The file starts with the size of a text that says where each tensor is. The numbers come after. */
static char *description;
static uint16_t *numbers;

/* The weights that the program was given, and their numbers. */
enum { MOST = 1024 };
static struct {
    trognon_numbers value;
    const uint16_t *numbers;
} given[MOST];
static int count;

static void stop(const char *what, const char *name) {
    fprintf(stderr, "%s: %s\n", name, what);
    exit(1);
}

/* The file holds the first 16 bits of numbers of 32 bits. Trognon reads real numbers of 16 bits. */
static uint16_t converted(uint16_t first_bits) {
    uint32_t bits = (uint32_t)first_bits << 16;
    float number;
    memcpy(&number, &bits, sizeof number);
    _Float16 half = number;
    memcpy(&first_bits, &half, sizeof half);
    return first_bits;
}

void open_weights(const char *path) {
    FILE *file = fopen(path, "rb");
    if (!file) stop("cannot be read", path);
    fseek(file, 0, SEEK_END);
    size_t size = ftell(file);
    rewind(file);

    uint64_t length = 0;
    if (!fread(&length, sizeof length, 1, file) || length > size - sizeof length) stop("is not complete", path);
    size_t all = (size - sizeof length - length) / sizeof *numbers;
    description = calloc(length + 1, 1);
    numbers = malloc(all * sizeof *numbers);
    if (!description || !numbers) stop("takes too much memory", path);
    if (fread(description, 1, length, file) != length) stop("is not complete", path);
    if (fread(numbers, sizeof *numbers, all, file) != all) stop("is not complete", path);
    fclose(file);
    for (size_t i = 0; i < all; i++) numbers[i] = converted(numbers[i]);
}

/* A tensor is described as "name":{"dtype":"BF16","shape":[576],"data_offsets":[0,1152]}. */
static const uint16_t *find(const char *name, size_t bytes) {
    char quoted[128];
    snprintf(quoted, sizeof quoted, "\"%s\":", name);
    const char *found = strstr(description, quoted);
    found = found ? strstr(found, "\"data_offsets\":[") : NULL;
    size_t from, to;
    if (!found || sscanf(found, "\"data_offsets\":[%zu,%zu]", &from, &to) != 2)
        stop("is not in the file of the model", name);
    if (to - from != bytes) stop("has another size in the file of the model", name);
    return numbers + from / sizeof *numbers;
}

trognon_numbers weights(const char *name, uint32_t row, uint32_t rows) {
    if (count == MOST) stop("is one tensor too many", name);
    given[count].value = trognon_give(TROGNON_HALF, row, rows);
    given[count].numbers = find(name, (size_t)row * rows * sizeof *numbers);
    return given[count++].value;
}

void set_weights(void) {
    for (int i = 0; i < count; i++) check(trognon_set(given[i].value.value, given[i].numbers));
}

#include "tokenizer.h"
#include <search.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The tokens from 17 stand for one byte. Those from 252 join two others. */
enum { START = 1, BYTES = 17, PAIRS = 252, TOKENS = 49152 };

static unsigned char bytes[PAIRS];
static uint32_t token_of[256];
static uint32_t left_of[TOKENS];
static uint32_t right_of[TOKENS];

/* The names of the tokens are in the hash table of the C library. */
static void add_name(const char *name, uint32_t token) {
    ENTRY entry;
    entry.key = strdup(name);
    entry.data = (void *)(uintptr_t)token;
    hsearch(entry, ENTER);
}

static uint32_t find_name(char *name) {
    ENTRY entry;
    entry.key = name;
    entry.data = NULL;
    ENTRY *found = hsearch(entry, FIND);
    if (!found) {
        fprintf(stderr, "model/merges.txt joins an unknown token\n");
        exit(1);
    }
    return (uintptr_t)found->data;
}

/* The file writes each byte as a visible character. The bytes that are not visible take the
 * characters from 256. */
static int character_of(int byte) {
    if (byte <= ' ') return 256 + byte;
    if (byte >= 127 && byte <= 160) return 289 + byte - 127;
    if (byte == 173) return 323;
    return byte;
}

static void load_bytes(void) {
    /* No token stands for these bytes. */
    static const char missing[] = "\4\6\23\24\26\35\300\301\361\362\365"
                                  "\366\367\370\371\372\373\374\375\376\377";
    uint32_t token = BYTES;
    for (int character = '!'; character <= 323; character++) {
        for (int byte = 0; byte < 256; byte++) {
            if (character_of(byte) != character) continue;
            if (memchr(missing, byte, sizeof missing - 1)) continue;

            /* The character in UTF-8, on one byte or two. */
            char name[3] = {0};
            if (character < 128) {
                name[0] = character;
            } else {
                name[0] = 192 | character >> 6;
                name[1] = 128 | (character & 63);
            }
            add_name(name, token);
            bytes[token] = byte;
            token_of[byte] = token;
            token++;
        }
    }
}

static void load_pairs(void) {
    FILE *file = fopen("model/merges.txt", "r");
    if (!file) {
        perror("model/merges.txt");
        exit(1);
    }
    char title[64];
    fgets(title, sizeof title, file);

    char left[1024];
    char right[512];
    for (uint32_t token = PAIRS; token < TOKENS; token++) {
        if (fscanf(file, "%511s %511s", left, right) != 2) break;
        left_of[token] = find_name(left);
        right_of[token] = find_name(right);
        strcat(left, right);
        add_name(left, token);
    }
    fclose(file);
}

/* Replaces each `left_of[token]` followed by `right_of[token]` with `token`, from `start` on. */
static void join(struct text *text, uint32_t start, uint32_t token) {
    uint32_t length = start;
    for (uint32_t i = start; i < text->length; i++) {
        uint32_t now = text->tokens[i];
        int has_next = i + 1 < text->length;
        if (now == left_of[token] && has_next && text->tokens[i + 1] == right_of[token]) {
            now = token;
            i++;
        }
        text->tokens[length] = now;
        length++;
    }
    text->length = length;
}

static void add_token(struct text *text, uint32_t token) {
    if (text->length == LONGEST) {
        fprintf(stderr, "The question is too long.\n");
        exit(1);
    }
    text->tokens[text->length] = token;
    text->length++;
}

/* Adds one token for each byte, then joins the pairs, in the order of the tokens. */
static void add_words(struct text *text, const char *words) {
    uint32_t start = text->length;
    for (size_t i = 0; words[i] != 0; i++) {
        unsigned char byte = words[i];
        add_token(text, token_of[byte]);
    }
    for (uint32_t token = PAIRS; token < TOKENS; token++) {
        join(text, start, token);
    }
}

void tokenize_question(const char *question, struct text *text) {
    hcreate(2 * TOKENS);
    load_bytes();
    load_pairs();

    /* A conversation, in the form that the model learned. */
    text->length = 0;
    add_token(text, START);
    add_words(text, "system\nYou are a helpful AI assistant named SmolLM, trained by Hugging Face");
    add_token(text, END);
    add_words(text, "\n");
    add_token(text, START);
    add_words(text, "user\n");
    add_words(text, question);
    add_token(text, END);
    add_words(text, "\n");
    add_token(text, START);
    add_words(text, "assistant\n");
}

void print_token(uint32_t token) {
    if (token >= PAIRS) {
        print_token(left_of[token]);
        print_token(right_of[token]);
    } else if (token >= BYTES) {
        putchar(bytes[token]);
        fflush(stdout);
    }
}

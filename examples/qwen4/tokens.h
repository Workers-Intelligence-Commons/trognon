// Cuts a text into the tokens of Qwen4, and gives the text of a token.
#pragma once
#include "gguf.h"

typedef struct tokenizer tokenizer;

tokenizer *tokenizer_open(const gguf *);
void tokenizer_close(tokenizer *);
// Writes the tokens of this text, and gives how many there are. There are never more tokens than bytes. The name of a
// special token in the text, such as <|im_start|>, gives this token.
size_t tokenizer_read(const tokenizer *, const char *text, size_t length, uint32_t *tokens);
// Writes the bytes of this token to a file. A token can hold a part of a character.
void tokenizer_write(const tokenizer *, uint32_t token, FILE *to);

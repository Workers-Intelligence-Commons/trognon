/* Answers a question with SmolLM2, a small language model.
 *
 *     make
 *     ./smollm2 "What is the moon?"
 */
#include "tokenizer.h"
#include "trognon.h"
#include "weights.h"
#include <stdio.h>
#include <stdlib.h>

/* Reads one token of the text, and gives the most likely next one. */
static uint32_t next_token(trognon_program *model, uint32_t token, uint32_t place) {
    uint32_t count = place + 1;
    uint32_t next = 0;

    /* What stays NULL is not given again, or not copied back. */
    const void *given[GIVEN] = {NULL};
    given[0] = &token;
    given[1] = &place;
    given[2] = &count;
    void *results[RESULTS] = {NULL};
    results[NEXT] = &next;

    const trognon_error *error = trognon_run(model, given, results);
    if (error) {
        printf("%s\n", error->message);
        exit(1);
    }
    return next;
}

int main(int count, char **words) {
    if (count != 2) {
        printf("Usage: %s \"What is the moon?\"\n", words[0]);
        return 1;
    }

    char program[65536];
    read_program("smollm2.program", program, sizeof program);
    trognon_program *model;
    const trognon_error *error = trognon_prepare(program, NULL, &model);
    if (error) {
        printf("%s\n", error->message);
        return 1;
    }

    /* The first run puts the weights on the graphics card, where they stay. */
    const void *weights[GIVEN];
    load_weights(weights);
    error = trognon_run(model, weights, NULL);
    if (error) {
        printf("%s\n", error->message);
        return 1;
    }

    struct text question;
    tokenize_question(words[1], &question);

    uint32_t token = END;
    for (uint32_t i = 0; i < question.length; i++) {
        token = next_token(model, question.tokens[i], i);
    }
    for (uint32_t i = question.length; i < LONGEST; i++) {
        if (token == END) break;
        print_token(token);
        token = next_token(model, token, i);
    }
    printf("\n");

    trognon_free(model);
    return 0;
}

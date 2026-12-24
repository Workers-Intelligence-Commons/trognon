/* Answers a question with SmolLM2, a small language model.
 *
 *     make
 *     ./smollm2 "What is the moon?"
 */
#include "smollm2.h"
#include "tokenizer.h"
#include <stdio.h>

int main(int count, char **words) {
    if (count != 2) {
        printf("Usage: %s \"What is the moon?\"\n", words[0]);
        return 1;
    }

    smollm2 model = load_model();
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

    trognon_free(model.program);
    return 0;
}

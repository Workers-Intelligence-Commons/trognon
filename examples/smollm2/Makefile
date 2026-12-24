ROOT = ../..
LIBRARY = $(ROOT)/target/release
MODEL = https://huggingface.co/HuggingFaceTB/SmolLM2-135M-Instruct/resolve/12fd25f77366fa6b3b4b768ec3050bf629380bac

smollm2: main.c smollm2.c smollm2.h weights.c weights.h tokenizer.c tokenizer.h $(ROOT)/include/trognon.h | library model/model.safetensors model/merges.txt
	$(CC) -O2 -Wall -Wextra -I$(ROOT)/include main.c smollm2.c weights.c tokenizer.c -o $@ -L$(LIBRARY) -ltrognon -lm -Wl,-rpath,'$$ORIGIN/$(LIBRARY)'

library:
	cargo build --release --package trognon

model/%:
	mkdir -p model
	curl --fail --location --output $@.part $(MODEL)/$*
	mv $@.part $@

.PHONY: library

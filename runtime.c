#include <gc/gc.h>
#include <stdint.h>
#include <stdio.h>

extern int64_t rix_main(void);

// Heap object kinds stored in bits [63:56] of the 64-bit header word
#define HEAP_KIND_STR    1ULL
#define HEAP_KIND_STRUCT 2ULL
#define HEAP_KIND_ENUM   3ULL

#define HEAP_KIND(hdr)    (((uint64_t)(hdr) >> 56) & 0xFFULL)
#define HEAP_VARIANT(hdr) (((uint64_t)(hdr) >> 32) & 0xFFFFFFULL)
#define HEAP_AUX(hdr)     ((uint32_t)((uint64_t)(hdr) & 0xFFFFFFFFULL))

#define MAKE_HEADER(kind, variant, aux) \
	((int64_t)((((uint64_t)(kind) & 0xFFULL) << 56) | \
	           (((uint64_t)(variant) & 0xFFFFFFULL) << 32) | \
	           ((uint64_t)(aux) & 0xFFFFFFFFULL)))

typedef struct {
	int64_t header;
	char data[];
} RixStr;

int64_t rix_print(int64_t val) {
	if ((val & 1) == 1) {
		printf("%lld\n", (long long)(val >> 1));
	} else if (val == 6) {
		printf("true\n");
	} else if (val == 2) {
		printf("false\n");
	} else if (val == 4) {
		printf("unit\n");
	} else if ((val & 0b111) == 0 && val != 0) {
		int64_t hdr = *(int64_t *)(uintptr_t)val;
		uint64_t kind = HEAP_KIND(hdr);
		if (kind == HEAP_KIND_STR) {
			const RixStr *s = (const RixStr *)(uintptr_t)val;
			printf("%.*s\n", (int)HEAP_AUX(hdr), s->data);
		} else {
			printf("<heap kind=%llu 0x%llx>\n",
			       (unsigned long long)kind,
			       (unsigned long long)val);
		}
	} else {
		printf("<unknown 0x%llx>\n", (unsigned long long)val);
	}
	return 4; // tag::UNIT
}

int main(void) {
	GC_INIT();
	int64_t result = rix_main();
	if ((result & 1) == 1) {
		printf("rix_main => %lld\n", (long long)(result >> 1));
	}
	return 0;
}
#include <stdint.h>
#include <stdio.h>

extern int64_t rix_main(void);

int64_t rix_print(int64_t val) {
	if ((val & 1) == 1) {
		printf("%lld\n", (long long)(val >> 1));
	} else if (val == 6) {
		printf("true\n");
	} else if (val == 2) {
		printf("false\n");
	} else if (val == 4) {
		printf("unit\n");
	} else if ((val & 0b111) == 0) {
		printf("<heap 0x%llx>\n", (unsigned long long)val);
	} else {
		printf("<unknown 0x%llx>\n", (unsigned long long)val);
	}
	return 4; // tag::UNIT
}

int main(void) {
	int64_t result = rix_main();
	if ((result & 1) == 1) {
		printf("rix_main => %lld\n", (long long)(result >> 1));
	}
	return 0;
}
#include <windows.h>
#include <stdint.h>

typedef void (*seh_fn_t)(void *ctx);

uint32_t seh_call(seh_fn_t fn, void *ctx) {
    __try {
        fn(ctx);
        return 0;
    } __except (
        (GetExceptionCode() == EXCEPTION_BREAKPOINT ||
         GetExceptionCode() == EXCEPTION_SINGLE_STEP)
            ? EXCEPTION_CONTINUE_SEARCH
            : EXCEPTION_EXECUTE_HANDLER
    ) {
        return (uint32_t)GetExceptionCode();
    }
}

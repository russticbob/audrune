/* libretro's logging callback is variadic; keep its real C ABI. */
#include <stdarg.h>
#include <stdio.h>
void audrune_retro_log(int level, const char *format, ...) {
    if (level < 1 || !format) return;
    va_list args;
    va_start(args, format);
    vfprintf(stderr, format, args);
    va_end(args);
}

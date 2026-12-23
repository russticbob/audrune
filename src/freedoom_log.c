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

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <io.h>
#include <fcntl.h>

/* The Rust worker writes binary RGB frames to the returned duplicate.
 * Redirect both the process standard handle and this CRT's stdout before
 * loading native engines, so their diagnostic messages cannot corrupt frames.
 */
void *audrune_reserve_frame_pipe(void) {
    HANDLE old = GetStdHandle(STD_OUTPUT_HANDLE);
    HANDLE err = GetStdHandle(STD_ERROR_HANDLE);
    HANDLE frame = NULL;
    if (!old || old == INVALID_HANDLE_VALUE || !err || err == INVALID_HANDLE_VALUE)
        return NULL;
    if (!DuplicateHandle(GetCurrentProcess(), old, GetCurrentProcess(), &frame,
                         0, FALSE, DUPLICATE_SAME_ACCESS))
        return NULL;
    if (_dup2(_fileno(stderr), _fileno(stdout)) != 0 ||
        !SetStdHandle(STD_OUTPUT_HANDLE, err)) {
        CloseHandle(frame);
        return NULL;
    }
    return frame;
}
#endif

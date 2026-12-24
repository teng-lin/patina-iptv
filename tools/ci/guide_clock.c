// Linux libtest replay only. Preload on the app test executable, never the build.
#define _GNU_SOURCE
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

_Static_assert(sizeof(long) == 8, "guide replay requires 64-bit Linux");

static time_t stamp;
static char receipt[256];
static size_t length;
static atomic_flag reported = ATOMIC_FLAG_INIT;

// isolated.rs re-execs the test binary with both identifiers before starting workers.
__attribute__((constructor)) static void configure(void) {
    const char *name = getenv("IPTV_RS_TEST_CHILD");
    if (!name)
        return;
    const char *scenario = getenv("IPTV_TEST_SCENARIO");
    const char *minute = getenv("IPTV_TEST_GUIDE_MINUTE");
    if (!scenario || strcmp(name, scenario) || strncmp(name, "sports_watch::", 14) ||
        strspn(name, "abcdefghijklmnopqrstuvwxyz0123456789_:") != strlen(name) ||
        !minute || strlen(minute) != 2 || minute[0] < '0' || minute[0] > '5' ||
        minute[1] < '0' || minute[1] > '9')
        _exit(125);

    // 2026-12-24 05:mm:15 UTC. Freeze only the guide's wall-clock input.
    time_t target = 1798088415L + 60 * (10 * (minute[0] - '0') + minute[1] - '0');
    int n = snprintf(receipt, sizeof receipt, "REPLAY %ld %s\n", (long)target, name);
    if (n <= 0 || (size_t)n >= sizeof receipt || unsetenv("LD_PRELOAD"))
        _exit(125);
    length = (size_t)n;
    stamp = target;
}

int clock_gettime(clockid_t id, struct timespec *t) {
    int rc = syscall(SYS_clock_gettime, id, t);
    if (!rc && id == CLOCK_REALTIME && stamp) {
        *t = (struct timespec){.tv_sec = stamp};
        if (!atomic_flag_test_and_set(&reported) &&
            write(STDERR_FILENO, receipt, length) != (ssize_t)length)
            _exit(125);
    }
    return rc;
}

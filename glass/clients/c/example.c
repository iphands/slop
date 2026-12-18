/* example.c — print N glass packets: `glass_c_example [count] [raw]` (default 60; "raw" also asks
 * for the uncorrected data). */
#include "glass.h"

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    long count = argc > 1 ? strtol(argv[1], NULL, 10) : 60;
    int want_raw = argc > 2 && strcmp(argv[2], "raw") == 0;
    glass_client *gc = glass_connect(NULL);
    if (!gc) {
        fprintf(stderr, "glass_connect: %s (is glassd running?)\n", strerror(errno));
        return 1;
    }
    if (want_raw && glass_want_raw(gc, 1) != 0) fprintf(stderr, "glass_want_raw failed\n");
    glass_pose p;
    glass_raw raw;
    long with_raw = 0;
    for (long i = 0; i < count; i++) {
        int r = glass_recv_full(gc, &p, &raw);
        if (r < 0) {
            fprintf(stderr, "glass_recv: %s after %ld packets\n", strerror(-r), i);
            glass_close(gc);
            return 1;
        }
        printf("seq %8llu flags %#06x viewpoint (%7.1f, %7.1f, %7.1f) mm\n",
               (unsigned long long)p.seq, (unsigned)p.flags, p.viewpoint[0] * 1e3,
               p.viewpoint[1] * 1e3, p.viewpoint[2] * 1e3);
        if (r == 2) {
            with_raw++;
            printf("             uncorrected   (%7.1f, %7.1f, %7.1f) mm  turn gain %.2f\n",
                   raw.smooth_viewpoint[0] * 1e3, raw.smooth_viewpoint[1] * 1e3,
                   raw.smooth_viewpoint[2] * 1e3, raw.turn_gain);
        }
    }
    printf("ok: %ld packets (%ld with raw data), %llu seq gaps, %llu decode errors\n", count,
           with_raw, (unsigned long long)glass_seq_gaps(gc),
           (unsigned long long)glass_decode_errors(gc));
    glass_close(gc);
    return 0;
}

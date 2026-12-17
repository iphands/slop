/* example.c — print N glass packets: `glass_c_example [count]` (default 60). */
#include "glass.h"

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    long count = argc > 1 ? strtol(argv[1], NULL, 10) : 60;
    glass_client *gc = glass_connect(NULL);
    if (!gc) {
        fprintf(stderr, "glass_connect: %s (is glassd running?)\n", strerror(errno));
        return 1;
    }
    glass_pose p;
    for (long i = 0; i < count; i++) {
        int r = glass_recv(gc, &p);
        if (r < 0) {
            fprintf(stderr, "glass_recv: %s after %ld packets\n", strerror(-r), i);
            glass_close(gc);
            return 1;
        }
        printf("seq %8llu flags %#06x viewpoint (%7.1f, %7.1f, %7.1f) mm\n",
               (unsigned long long)p.seq, (unsigned)p.flags, p.viewpoint[0] * 1e3,
               p.viewpoint[1] * 1e3, p.viewpoint[2] * 1e3);
    }
    printf("ok: %ld packets, %llu seq gaps, %llu decode errors\n", count,
           (unsigned long long)glass_seq_gaps(gc), (unsigned long long)glass_decode_errors(gc));
    glass_close(gc);
    return 0;
}

/* glass_client.c — minimal C client for glass pose packets. See include/glass.h. */
#define _GNU_SOURCE
#include "glass.h"

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

struct glass_client {
    int fd;
    int have_seq;
    uint64_t last_seq;
    uint64_t seq_gaps;
    uint64_t decode_errors;
};

static int default_path(char *buf, size_t len) {
    const char *env = getenv("GLASS_SOCKET");
    int n;
    if (env && *env) {
        n = snprintf(buf, len, "%s", env);
    } else if ((env = getenv("XDG_RUNTIME_DIR")) && *env) {
        n = snprintf(buf, len, "%s/glass/track.sock", env);
    } else {
        n = snprintf(buf, len, "/tmp/glass-%u/track.sock", (unsigned)getuid());
    }
    return (n > 0 && (size_t)n < len) ? 0 : -1;
}

glass_client *glass_connect(const char *path) {
    struct sockaddr_un addr;
    char def[sizeof addr.sun_path];
    if (!path) {
        if (default_path(def, sizeof def) != 0) {
            errno = ENAMETOOLONG;
            return NULL;
        }
        path = def;
    }
    if (strlen(path) >= sizeof addr.sun_path) {
        errno = ENAMETOOLONG;
        return NULL;
    }
    memset(&addr, 0, sizeof addr);
    addr.sun_family = AF_UNIX;
    memcpy(addr.sun_path, path, strlen(path) + 1);

    int fd = socket(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0);
    if (fd < 0) return NULL;
    if (connect(fd, (struct sockaddr *)&addr, sizeof addr) != 0) {
        int e = errno;
        close(fd);
        errno = e;
        return NULL;
    }
    glass_client *gc = calloc(1, sizeof *gc);
    if (!gc) {
        close(fd);
        errno = ENOMEM;
        return NULL;
    }
    gc->fd = fd;
    return gc;
}

/* One recv. Returns 1 = valid packet in *out, 0 = nothing queued / invalid message, <0 = -errno. */
static int recv_one(glass_client *gc, glass_pose *out, int flags) {
    unsigned char buf[256]; /* larger than a v1 packet: an over-long message is an error */
    ssize_t n;
    do {
        n = recv(gc->fd, buf, sizeof buf, flags);
    } while (n < 0 && errno == EINTR);
    if (n < 0) return (errno == EAGAIN || errno == EWOULDBLOCK) ? 0 : -errno;
    if (n == 0) return -ECONNRESET;
    uint16_t version;
    memcpy(&version, buf + 4, sizeof version);
    if (n != GLASS_PACKET_LEN || memcmp(buf, GLASS_MAGIC, 4) != 0 || version == 0) {
        gc->decode_errors++;
        return 0;
    }
    memcpy(out, buf, GLASS_PACKET_LEN);
    if (gc->have_seq && out->seq > gc->last_seq + 1) gc->seq_gaps += out->seq - gc->last_seq - 1;
    gc->last_seq = out->seq;
    gc->have_seq = 1;
    return 1;
}

int glass_latest(glass_client *gc, glass_pose *out) {
    int got = 0;
    for (;;) {
        uint64_t bad = gc->decode_errors;
        int r = recv_one(gc, out, MSG_DONTWAIT);
        if (r < 0) return r;
        if (r == 1) {
            got = 1;
            continue;
        }
        if (gc->decode_errors != bad) continue; /* skip the bad message, keep draining */
        return got;
    }
}

int glass_recv(glass_client *gc, glass_pose *out) {
    for (;;) {
        int r = recv_one(gc, out, 0);
        if (r != 0) return r;
    }
}

int glass_fd(const glass_client *gc) { return gc->fd; }
uint64_t glass_seq_gaps(const glass_client *gc) { return gc->seq_gaps; }
uint64_t glass_decode_errors(const glass_client *gc) { return gc->decode_errors; }

void glass_close(glass_client *gc) {
    if (!gc) return;
    close(gc->fd);
    free(gc);
}

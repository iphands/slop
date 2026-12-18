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

/*
 * One recv. Returns 1 = valid packet in *out, 2 = also its raw block in *raw (when raw != NULL),
 * 0 = nothing queued / invalid message, <0 = -errno.
 */
static int recv_one(glass_client *gc, glass_pose *out, glass_raw *raw, int flags) {
    unsigned char buf[1024]; /* room for a raw block that has grown */
    ssize_t n;
    do {
        n = recv(gc->fd, buf, sizeof buf, flags);
    } while (n < 0 && errno == EINTR);
    if (n < 0) return (errno == EAGAIN || errno == EWOULDBLOCK) ? 0 : -errno;
    if (n == 0) return -ECONNRESET;
    uint16_t version = 0;
    int ok = n >= GLASS_PACKET_LEN && memcmp(buf, GLASS_MAGIC, 4) == 0;
    if (ok) memcpy(&version, buf + 4, sizeof version);
    ok = ok && version != 0;
    int has_raw = n > GLASS_PACKET_LEN;
    glass_raw r;
    if (ok && has_raw) {
        ok = n >= GLASS_PACKET_LEN + GLASS_RAW_LEN;
        if (ok) {
            memcpy(&r, buf + GLASS_PACKET_LEN, sizeof r);
            ok = memcmp(r.magic, GLASS_RAW_MAGIC, 4) == 0 && r.version != 0 &&
                 r.len == n - GLASS_PACKET_LEN;
        }
    }
    if (!ok) {
        gc->decode_errors++;
        return 0;
    }
    memcpy(out, buf, GLASS_PACKET_LEN);
    if (gc->have_seq && out->seq > gc->last_seq + 1) gc->seq_gaps += out->seq - gc->last_seq - 1;
    gc->last_seq = out->seq;
    gc->have_seq = 1;
    if (!has_raw || !raw) return 1;
    *raw = r;
    return 2;
}

int glass_latest_full(glass_client *gc, glass_pose *out, glass_raw *raw) {
    int got = 0;
    for (;;) {
        uint64_t bad = gc->decode_errors;
        int r = recv_one(gc, out, raw, MSG_DONTWAIT);
        if (r < 0) return r;
        if (r > 0) {
            got = r;
            continue;
        }
        if (gc->decode_errors != bad) continue; /* skip the bad message, keep draining */
        return got;
    }
}

int glass_recv_full(glass_client *gc, glass_pose *out, glass_raw *raw) {
    for (;;) {
        int r = recv_one(gc, out, raw, 0);
        if (r != 0) return r;
    }
}

int glass_latest(glass_client *gc, glass_pose *out) { return glass_latest_full(gc, out, NULL); }
int glass_recv(glass_client *gc, glass_pose *out) { return glass_recv_full(gc, out, NULL); }

int glass_set(glass_client *gc, uint16_t op, float value) {
    glass_control c = {.version = 1, .op = op, .value = value};
    memcpy(c.magic, GLASS_CONTROL_MAGIC, sizeof c.magic);
    ssize_t n;
    do {
        n = send(gc->fd, &c, sizeof c, MSG_DONTWAIT | MSG_NOSIGNAL);
    } while (n < 0 && errno == EINTR);
    return n < 0 ? -errno : 0;
}

int glass_want_raw(glass_client *gc, int on) { return glass_set(gc, GLASS_OP_RAW, on ? 1.0f : 0.0f); }

int glass_fd(const glass_client *gc) { return gc->fd; }
uint64_t glass_seq_gaps(const glass_client *gc) { return gc->seq_gaps; }
uint64_t glass_decode_errors(const glass_client *gc) { return gc->decode_errors; }

void glass_close(glass_client *gc) {
    if (!gc) return;
    close(gc->fd);
    free(gc);
}

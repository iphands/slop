/*
 * glass.h — C ABI for glass pose packets (protocol v1) and a tiny client.
 *
 * glassd pushes one 128-byte packet per processed camera frame to every client connected to an
 * AF_UNIX / SOCK_SEQPACKET socket. Each recv() returns exactly one packet. This struct mirrors
 * `glass_proto::Packet` (crates/glass-proto/src/lib.rs) byte for byte; both sides assert every
 * offset at compile time.
 *
 * Units: metres, radians, CLOCK_MONOTONIC nanoseconds. Spatial fields are in the SCREEN frame:
 * origin at the centre of the visible display area, +X right, +Y up, +Z toward the viewer.
 *
 * Usage:
 *     glass_client *gc = glass_connect(NULL);          // NULL = default socket path
 *     glass_pose p;
 *     if (glass_latest(gc, &p) > 0 && (p.flags & GLASS_FLAG_FACE)) { use p.viewpoint; }
 *     glass_close(gc);
 */
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#define GLASS_STATIC_ASSERT(cond, msg) static_assert(cond, msg)
#else
#define GLASS_STATIC_ASSERT(cond, msg) _Static_assert(cond, msg)
#endif

#define GLASS_MAGIC "GLS1" /* first 4 bytes, no terminator on the wire */
#define GLASS_VERSION 1
#define GLASS_PACKET_LEN 128

#define GLASS_FLAG_FACE (1u << 0)       /* head pose and viewpoint valid */
#define GLASS_FLAG_EYES (1u << 1)       /* eye fields valid */
#define GLASS_FLAG_PREDICTED (1u << 2)  /* extrapolated, no fresh measurement */
#define GLASS_FLAG_SCREEN_CAL (1u << 3) /* camera->screen transform from config */

typedef struct glass_pose {
    uint8_t magic[4];         /*   0  "GLS1" */
    uint16_t version;         /*   4  writer's protocol version (>= 1) */
    uint16_t flags;           /*   6  GLASS_FLAG_*; ignore unknown bits */
    uint64_t seq;             /*   8  +1 per packet; a gap = this reader missed packets */
    uint64_t t_capture_ns;    /*  16  camera buffer timestamp, CLOCK_MONOTONIC */
    uint64_t t_publish_ns;    /*  24  CLOCK_MONOTONIC just before send */
    float head_pos[3];        /*  32  head centre (m) */
    float head_quat[4];       /*  44  x,y,z,w; identity = upright, facing the screen */
    float eye_l[3];           /*  60  user's left eye (m) */
    float eye_r[3];           /*  72  user's right eye (m) */
    float viewpoint[3];       /*  84  eye midpoint (m) — use this for mono rendering */
    float viewpoint_vel[3];   /*  96  d(viewpoint)/dt (m/s) */
    float gaze_yaw_pitch[2];  /* 108  gaze relative to head (rad), low accuracy */
    float confidence;         /* 116  0..1 */
    uint32_t cam_fps_milli;   /* 120  camera fps x 1000 */
    uint32_t reserved;        /* 124  0 */
} glass_pose;

GLASS_STATIC_ASSERT(sizeof(float) == 4, "float must be 32-bit");
GLASS_STATIC_ASSERT(sizeof(glass_pose) == GLASS_PACKET_LEN, "glass_pose must be 128 bytes");
GLASS_STATIC_ASSERT(offsetof(glass_pose, magic) == 0, "magic");
GLASS_STATIC_ASSERT(offsetof(glass_pose, version) == 4, "version");
GLASS_STATIC_ASSERT(offsetof(glass_pose, flags) == 6, "flags");
GLASS_STATIC_ASSERT(offsetof(glass_pose, seq) == 8, "seq");
GLASS_STATIC_ASSERT(offsetof(glass_pose, t_capture_ns) == 16, "t_capture_ns");
GLASS_STATIC_ASSERT(offsetof(glass_pose, t_publish_ns) == 24, "t_publish_ns");
GLASS_STATIC_ASSERT(offsetof(glass_pose, head_pos) == 32, "head_pos");
GLASS_STATIC_ASSERT(offsetof(glass_pose, head_quat) == 44, "head_quat");
GLASS_STATIC_ASSERT(offsetof(glass_pose, eye_l) == 60, "eye_l");
GLASS_STATIC_ASSERT(offsetof(glass_pose, eye_r) == 72, "eye_r");
GLASS_STATIC_ASSERT(offsetof(glass_pose, viewpoint) == 84, "viewpoint");
GLASS_STATIC_ASSERT(offsetof(glass_pose, viewpoint_vel) == 96, "viewpoint_vel");
GLASS_STATIC_ASSERT(offsetof(glass_pose, gaze_yaw_pitch) == 108, "gaze_yaw_pitch");
GLASS_STATIC_ASSERT(offsetof(glass_pose, confidence) == 116, "confidence");
GLASS_STATIC_ASSERT(offsetof(glass_pose, cam_fps_milli) == 120, "cam_fps_milli");
GLASS_STATIC_ASSERT(offsetof(glass_pose, reserved) == 124, "reserved");

/* Opaque connection handle. */
typedef struct glass_client glass_client;

/*
 * Connect to `path`, or when NULL to the default: $GLASS_SOCKET, else
 * $XDG_RUNTIME_DIR/glass/track.sock, else /tmp/glass-<uid>/track.sock.
 * Returns NULL on failure (errno set).
 */
glass_client *glass_connect(const char *path);

/*
 * Non-blocking: drain everything queued and copy the newest valid packet to *out.
 * Returns 1 if a new packet was stored, 0 if nothing new, -errno on error
 * (-ECONNRESET when glassd went away).
 */
int glass_latest(glass_client *gc, glass_pose *out);

/* Blocking: wait for the next valid packet. Returns 1, or -errno on error. */
int glass_recv(glass_client *gc, glass_pose *out);

/* The socket fd, for a host program's own poll()/epoll loop. */
int glass_fd(const glass_client *gc);

/* Packets this client skipped according to seq, and messages that failed validation. */
uint64_t glass_seq_gaps(const glass_client *gc);
uint64_t glass_decode_errors(const glass_client *gc);

void glass_close(glass_client *gc);

#ifdef __cplusplus
} /* extern "C" */
#endif

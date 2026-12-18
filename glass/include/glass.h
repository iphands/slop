/*
 * glass.h — C ABI for glass pose packets (protocol v2) and a tiny client.
 *
 * glassd pushes one message per processed camera frame to every client connected to an AF_UNIX /
 * SOCK_SEQPACKET socket. A client chooses what it gets:
 *   - corrected only (the default): a 128-byte glass_pose; `viewpoint` is the eye to render from.
 *   - corrected + raw (after glass_want_raw): the same glass_pose followed by a glass_raw.
 * These structs mirror `glass_proto::{Packet, Raw, Control}` (crates/glass-proto/src/lib.rs) byte
 * for byte; both sides assert every offset at compile time.
 *
 * Units: metres, radians, CLOCK_MONOTONIC nanoseconds. Spatial fields are in the SCREEN frame:
 * origin at the centre of the visible display area, +X right, +Y up, +Z toward the viewer.
 *
 * Usage:
 *     glass_client *gc = glass_connect(NULL);          // NULL = default socket path
 *     glass_pose p;
 *     if (glass_latest(gc, &p) > 0 && (p.flags & GLASS_FLAG_FACE)) { use p.viewpoint; }
 *     glass_close(gc);
 *
 * With the raw data as well:
 *     glass_raw r;
 *     glass_want_raw(gc, 1);
 *     if (glass_latest_full(gc, &p, &r) == 2) { use p.viewpoint and r.smooth_viewpoint; }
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
#define GLASS_VERSION 2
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
    float eye_l[3];           /*  60  user's left eye (m), corrected */
    float eye_r[3];           /*  72  user's right eye (m), corrected */
    float viewpoint[3];       /*  84  corrected eye midpoint (m) — render from this */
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

#define GLASS_RAW_MAGIC "GLR1"
#define GLASS_RAW_LEN 192 /* may grow at the end: glass_raw.len has the writer's length */

#define GLASS_RAW_FLAG_DETECTED (1u << 0) /* the face detector ran on this frame */

/*
 * What lies behind a glass_pose, from the same frame.
 *   raw_*:    measured on this frame alone: no smoothing, no correction.
 *   smooth_*: smoothed, no correction.
 * No setting affects either. Pose fields are valid when the packet has GLASS_FLAG_FACE; the
 * settings always are.
 */
typedef struct glass_raw {
    uint8_t magic[4];              /*   0  "GLR1" */
    uint16_t version;              /*   4  >= 1 */
    uint16_t len;                  /*   6  bytes in the writer's block (>= 192) */
    uint32_t flags;                /*   8  GLASS_RAW_FLAG_*; ignore unknown bits */
    float fit_rms_px;              /*  12  head pose fit error */
    float raw_viewpoint[3];        /*  16  eye midpoint (m) */
    float raw_eye_l[3];            /*  28 */
    float raw_eye_r[3];            /*  40 */
    float raw_head_pos[3];         /*  52 */
    float raw_head_quat[4];        /*  64  x,y,z,w */
    float smooth_viewpoint[3];     /*  80 */
    float smooth_viewpoint_vel[3]; /*  92  (m/s) */
    float smooth_eye_l[3];         /* 104 */
    float smooth_eye_r[3];         /* 116 */
    float turn_gain;               /* 128  setting: share of eye motion kept on head turns */
    float turn_pivot[3];           /* 132  setting: neck pivot -> eyes, head axes (m) */
    float z_gain;                  /* 144  setting: scale of distance changes around z_ref */
    float z_ref;                   /* 148  setting (m) */
    uint32_t t_deliver_ns;         /* 152  camera timestamp -> frame received */
    uint32_t t_detect_ns;          /* 156  stage times, 0 = did not run */
    uint32_t t_warp_ns;            /* 160 */
    uint32_t t_landmarks_ns;       /* 164 */
    uint32_t t_solve_ns;           /* 168 */
    uint32_t t_filter_ns;          /* 172 */
    uint32_t reserved[4];          /* 176  0 */
} glass_raw;

GLASS_STATIC_ASSERT(sizeof(glass_raw) == GLASS_RAW_LEN, "glass_raw must be 192 bytes");
GLASS_STATIC_ASSERT(offsetof(glass_raw, version) == 4, "raw version");
GLASS_STATIC_ASSERT(offsetof(glass_raw, len) == 6, "raw len");
GLASS_STATIC_ASSERT(offsetof(glass_raw, flags) == 8, "raw flags");
GLASS_STATIC_ASSERT(offsetof(glass_raw, fit_rms_px) == 12, "fit_rms_px");
GLASS_STATIC_ASSERT(offsetof(glass_raw, raw_viewpoint) == 16, "raw_viewpoint");
GLASS_STATIC_ASSERT(offsetof(glass_raw, raw_eye_l) == 28, "raw_eye_l");
GLASS_STATIC_ASSERT(offsetof(glass_raw, raw_eye_r) == 40, "raw_eye_r");
GLASS_STATIC_ASSERT(offsetof(glass_raw, raw_head_pos) == 52, "raw_head_pos");
GLASS_STATIC_ASSERT(offsetof(glass_raw, raw_head_quat) == 64, "raw_head_quat");
GLASS_STATIC_ASSERT(offsetof(glass_raw, smooth_viewpoint) == 80, "smooth_viewpoint");
GLASS_STATIC_ASSERT(offsetof(glass_raw, smooth_viewpoint_vel) == 92, "smooth_viewpoint_vel");
GLASS_STATIC_ASSERT(offsetof(glass_raw, smooth_eye_l) == 104, "smooth_eye_l");
GLASS_STATIC_ASSERT(offsetof(glass_raw, smooth_eye_r) == 116, "smooth_eye_r");
GLASS_STATIC_ASSERT(offsetof(glass_raw, turn_gain) == 128, "turn_gain");
GLASS_STATIC_ASSERT(offsetof(glass_raw, turn_pivot) == 132, "turn_pivot");
GLASS_STATIC_ASSERT(offsetof(glass_raw, z_gain) == 144, "z_gain");
GLASS_STATIC_ASSERT(offsetof(glass_raw, z_ref) == 148, "z_ref");
GLASS_STATIC_ASSERT(offsetof(glass_raw, t_deliver_ns) == 152, "t_deliver_ns");
GLASS_STATIC_ASSERT(offsetof(glass_raw, t_detect_ns) == 156, "t_detect_ns");
GLASS_STATIC_ASSERT(offsetof(glass_raw, t_warp_ns) == 160, "t_warp_ns");
GLASS_STATIC_ASSERT(offsetof(glass_raw, t_landmarks_ns) == 164, "t_landmarks_ns");
GLASS_STATIC_ASSERT(offsetof(glass_raw, t_solve_ns) == 168, "t_solve_ns");
GLASS_STATIC_ASSERT(offsetof(glass_raw, t_filter_ns) == 172, "t_filter_ns");
GLASS_STATIC_ASSERT(offsetof(glass_raw, reserved) == 176, "raw reserved");

#define GLASS_CONTROL_MAGIC "GLC1"

/* Settings for glass_set(). They change the corrected data for EVERY client. */
#define GLASS_OP_RAW 1        /* raw block on/off, this client only: use glass_want_raw() */
#define GLASS_OP_TURN_GAIN 2  /* 0..1 */
#define GLASS_OP_Z_GAIN 3     /* 0..2 */
#define GLASS_OP_Z_REF 4      /* metres, 0.1..3 */
#define GLASS_OP_Z_REF_HERE 5 /* z_ref = the user's distance now; value unused */

/* Client -> glassd message. */
typedef struct glass_control {
    uint8_t magic[4];  /*  0  "GLC1" */
    uint16_t version;  /*  4  1 */
    uint16_t op;       /*  6  GLASS_OP_* */
    float value;       /*  8  finite */
    uint32_t reserved; /* 12  0 */
} glass_control;

GLASS_STATIC_ASSERT(sizeof(glass_control) == 16, "glass_control must be 16 bytes");
GLASS_STATIC_ASSERT(offsetof(glass_control, version) == 4, "control version");
GLASS_STATIC_ASSERT(offsetof(glass_control, op) == 6, "control op");
GLASS_STATIC_ASSERT(offsetof(glass_control, value) == 8, "control value");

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

/*
 * Ask for the raw block as well (on != 0), or stop. Lasts for this connection. Never blocks.
 * Returns 0, or -errno (-EAGAIN: this glassd does not read control messages).
 */
int glass_want_raw(glass_client *gc, int on);

/*
 * glass_latest() / glass_recv() with the raw block: return 2 when *raw was filled too, 1 when the
 * packet came without one (just after glass_want_raw, or from an older glassd; *raw untouched).
 */
int glass_latest_full(glass_client *gc, glass_pose *out, glass_raw *raw);
int glass_recv_full(glass_client *gc, glass_pose *out, glass_raw *raw);

/* Change a setting (GLASS_OP_*) for every client. Never blocks. Returns 0, or -errno. */
int glass_set(glass_client *gc, uint16_t op, float value);

/* The socket fd, for a host program's own poll()/epoll loop. */
int glass_fd(const glass_client *gc);

/* Packets this client skipped according to seq, and messages that failed validation. */
uint64_t glass_seq_gaps(const glass_client *gc);
uint64_t glass_decode_errors(const glass_client *gc);

void glass_close(glass_client *gc);

#ifdef __cplusplus
} /* extern "C" */
#endif

/*
 * glass_client - test client for the AVYX glass lab (CI only, not shipped).
 *
 *   glass_client back                    an ordinary window with a busy pattern (what sits BEHIND the glass)
 *   glass_client glass none|blur|liquid [strength [W H [radius]]]  a translucent layer-shell panel that asks the compositor for a background material
 *
 * The material is requested with the compositor's zsingularity_blur protocol (blur / liquid) so the effect is rendered by the
 * compositor from what is really behind the panel. MIT licence.
 */
#define _GNU_SOURCE
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
#include <wayland-client.h>

#include "singularity-blur-unstable-v1-client-protocol.h"
#include "wlr-layer-shell-unstable-v1-client-protocol.h"
#include "xdg-shell-client-protocol.h"

static struct wl_compositor *comp;
static struct wl_shm *shm;
static struct xdg_wm_base *wm;
static struct zwlr_layer_shell_v1 *lshell;
static struct zsingularity_blur_manager_v1 *blurmgr;
static struct wl_surface *surf;
static int mode_back, blur_mode, blur_strength = 100;  /* mode: 0 none, 2 blur, 3 liquid; strength 1..100 */
static int W = 640, H = 420, configured;
static int RADIUS = 44;

static struct wl_buffer *make_buffer(int w, int h, void (*paint)(uint32_t *, int, int))
{
    int stride = w * 4, size = stride * h;
    int fd = memfd_create("glass", 0);
    if (fd < 0 || ftruncate(fd, size) < 0)
        exit(2);
    uint32_t *px = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    paint(px, w, h);
    struct wl_shm_pool *pool = wl_shm_create_pool(shm, fd, size);
    struct wl_buffer *b = wl_shm_pool_create_buffer(pool, 0, w, h, stride, WL_SHM_FORMAT_ARGB8888);
    wl_shm_pool_destroy(pool);
    close(fd);
    return b;
}

/* busy pattern: colour bars, diagonal lines, a checker block and big numerals made of rectangles */
static void paint_back(uint32_t *p, int w, int h)
{
    static const uint32_t bars[] = {0xffe63946, 0xfff4a261, 0xffe9c46a, 0xff2a9d8f, 0xff264653, 0xff8e7dbe, 0xff3a86ff, 0xfffb5607};
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) {
            uint32_t c = bars[(x * 8 / w) % 8];
            if (((x + y) / 14) % 2 == 0 && y > h / 2)
                c = 0xffffffff;
            if (x > w / 2 && y < h / 3 && (((x / 16) + (y / 16)) & 1))
                c = 0xff101010;
            if (abs(y - h / 2) < 5)
                c = 0xff000000;
            p[y * w + x] = c;
        }
}

/* translucent rounded panel, premultiplied: fill 16% white, rim 55% white, one opaque dark label pill */
static void paint_glass(uint32_t *p, int w, int h)
{
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) {
            float cx = fminf(fmaxf(x + 0.5f, RADIUS), w - RADIUS), cy = fminf(fmaxf(y + 0.5f, RADIUS), h - RADIUS);
            float d = hypotf(x + 0.5f - cx, y + 0.5f - cy) - RADIUS;      /* signed distance to the rounded rect */
            float cov = fminf(fmaxf(0.5f - d, 0.f), 1.f);
            float a = 0.16f;
            if (d > -2.5f)
                a = 0.55f;
            a *= cov;
            uint32_t v = (uint32_t)(a * 255.f + 0.5f);
            p[y * w + x] = (v << 24) | (v << 16) | (v << 8) | v;      /* premultiplied white */
        }
    for (int y = h / 2 - 16; y < h / 2 + 16; y++)
        for (int x = w / 2 - 90; x < w / 2 + 90; x++)
            p[y * w + x] = 0xf0181022;                                  /* opaque label: must stay crisp */
}

static void commit_buffer(void)
{
    struct wl_buffer *b = make_buffer(W, H, mode_back ? paint_back : paint_glass);
    wl_surface_attach(surf, b, 0, 0);
    if (!mode_back && blurmgr) {
        struct zsingularity_blur_v1 *fx = zsingularity_blur_manager_v1_get_blur(blurmgr, surf);
        zsingularity_blur_v1_set_mode(fx, blur_mode);
        zsingularity_blur_v1_set_corner_radius(fx, RADIUS);
        zsingularity_blur_v1_set_strength(fx, blur_strength);
        zsingularity_blur_v1_commit(fx);
    }
    wl_surface_damage_buffer(surf, 0, 0, W, H);
    wl_surface_commit(surf);
}

static void wm_ping(void *d, struct xdg_wm_base *b, uint32_t s) { xdg_wm_base_pong(b, s); }
static const struct xdg_wm_base_listener wm_l = {wm_ping};
static void xs_conf(void *d, struct xdg_surface *x, uint32_t s)
{
    xdg_surface_ack_configure(x, s);
    if (!configured) {
        configured = 1;
        commit_buffer();
    }
}
static const struct xdg_surface_listener xs_l = {xs_conf};
static void tl_conf(void *d, struct xdg_toplevel *t, int32_t w, int32_t h, struct wl_array *s) {}
static void tl_close(void *d, struct xdg_toplevel *t) { exit(0); }
static const struct xdg_toplevel_listener tl_l = {tl_conf, tl_close};
static void ls_conf(void *d, struct zwlr_layer_surface_v1 *l, uint32_t s, uint32_t w, uint32_t h)
{
    zwlr_layer_surface_v1_ack_configure(l, s);
    if (!configured) {
        configured = 1;
        commit_buffer();
    }
}
static void ls_closed(void *d, struct zwlr_layer_surface_v1 *l) { exit(0); }
static const struct zwlr_layer_surface_v1_listener ls_l = {ls_conf, ls_closed};

static void reg(void *d, struct wl_registry *r, uint32_t n, const char *i, uint32_t v)
{
    if (!strcmp(i, "wl_compositor")) comp = wl_registry_bind(r, n, &wl_compositor_interface, 4);
    else if (!strcmp(i, "wl_shm")) shm = wl_registry_bind(r, n, &wl_shm_interface, 1);
    else if (!strcmp(i, "xdg_wm_base")) { wm = wl_registry_bind(r, n, &xdg_wm_base_interface, 2); xdg_wm_base_add_listener(wm, &wm_l, NULL); }
    else if (!strcmp(i, "zwlr_layer_shell_v1")) lshell = wl_registry_bind(r, n, &zwlr_layer_shell_v1_interface, 1);
    else if (!strcmp(i, "zsingularity_blur_manager_v1")) blurmgr = wl_registry_bind(r, n, &zsingularity_blur_manager_v1_interface, v < 5 ? v : 5);
}
static void reg_rm(void *d, struct wl_registry *r, uint32_t n) {}
static const struct wl_registry_listener reg_l = {reg, reg_rm};

int main(int argc, char **argv)
{
    if (argc < 2) return 1;
    mode_back = !strcmp(argv[1], "back");
    if (!mode_back) {
        W = 560; H = 240;
        blur_mode = argc > 2 ? (!strcmp(argv[2], "liquid") ? 3 : !strcmp(argv[2], "blur") ? 2 : 0) : 3;
        if (argc > 3)
            blur_strength = atoi(argv[3]);
        if (argc > 5) {
            W = atoi(argv[4]);
            H = atoi(argv[5]);
        }
        if (argc > 6)
            RADIUS = atoi(argv[6]);
    }
    struct wl_display *dpy = wl_display_connect(NULL);
    if (!dpy) { fprintf(stderr, "no wayland display\n"); return 2; }
    struct wl_registry *r = wl_display_get_registry(dpy);
    wl_registry_add_listener(r, &reg_l, NULL);
    wl_display_roundtrip(dpy);
    if (!comp || !shm) { fprintf(stderr, "missing core globals\n"); return 2; }
    fprintf(stderr, "globals: xdg=%d layer=%d blur_protocol=%d\n", wm != NULL, lshell != NULL, blurmgr != NULL);
    surf = wl_compositor_create_surface(comp);
    if (mode_back) {
        struct xdg_surface *xs = xdg_wm_base_get_xdg_surface(wm, surf);
        xdg_surface_add_listener(xs, &xs_l, NULL);
        struct xdg_toplevel *tl = xdg_surface_get_toplevel(xs);
        xdg_toplevel_add_listener(tl, &tl_l, NULL);
        xdg_toplevel_set_app_id(tl, "glasslab-back");
        xdg_toplevel_set_title(tl, "glasslab-back");
        wl_surface_commit(surf);
    } else {
        struct zwlr_layer_surface_v1 *ls = zwlr_layer_shell_v1_get_layer_surface(lshell, surf, NULL, ZWLR_LAYER_SHELL_V1_LAYER_OVERLAY, "glasslab");
        zwlr_layer_surface_v1_add_listener(ls, &ls_l, NULL);
        zwlr_layer_surface_v1_set_size(ls, W, H);
        zwlr_layer_surface_v1_set_exclusive_zone(ls, -1);
        wl_surface_commit(surf);
    }
    while (wl_display_dispatch(dpy) != -1) {}
    return 0;
}

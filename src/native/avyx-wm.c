/*
 * avyx-wm - window list and window control for the AVYX shell.
 *
 * Talks to the compositor (labwc) through the wlr-foreign-toplevel-management protocol and speaks a tiny
 * line protocol on stdio so the Python shell does not need Wayland bindings:
 *
 *   stdout, one JSON object per line:
 *     {"ev":"ready"}
 *     {"id":3,"app_id":"org.avyx.Files","title":"Files","active":1,"min":0,"max":0,"full":0}   (sent after every change)
 *     {"id":3,"closed":true}
 *     {"ev":"error","msg":"..."}
 *   stdin, one command per line:
 *     activate ID | close ID | minimize ID | unminimize ID | maximize ID | unmaximize ID
 *
 * MIT licence. The protocol description (wlr-foreign-toplevel-management-unstable-v1.xml) keeps its own notice.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <wayland-client.h>

#include "wlr-foreign-toplevel-management-unstable-v1-client-protocol.h"

struct win {
    int id;
    struct zwlr_foreign_toplevel_handle_v1 *handle;
    char *app_id, *title;
    int maximized, minimized, activated, fullscreen;
    struct win *next;
};

static struct win *wins;
static int next_id = 1;
static struct wl_display *dpy;
static struct wl_seat *seat;
static struct zwlr_foreign_toplevel_manager_v1 *mgr;

static void json_str(const char *s)
{
    putchar('"');
    for (; s && *s; s++) {
        unsigned char c = (unsigned char)*s;
        if (c == '"' || c == '\\') {
            putchar('\\');
            putchar(c);
        } else if (c < 0x20) {
            printf("\\u%04x", c);
        } else {
            putchar(c);
        }
    }
    putchar('"');
}

static void emit(struct win *w)
{
    printf("{\"id\":%d,\"app_id\":", w->id);
    json_str(w->app_id ? w->app_id : "");
    printf(",\"title\":");
    json_str(w->title ? w->title : "");
    printf(",\"active\":%d,\"min\":%d,\"max\":%d,\"full\":%d}\n", w->activated, w->minimized, w->maximized, w->fullscreen);
    fflush(stdout);
}

static void set_str(char **dst, const char *v)
{
    free(*dst);
    *dst = strdup(v ? v : "");
}

static void h_title(void *d, struct zwlr_foreign_toplevel_handle_v1 *h, const char *t) { set_str(&((struct win *)d)->title, t); }
static void h_app_id(void *d, struct zwlr_foreign_toplevel_handle_v1 *h, const char *a) { set_str(&((struct win *)d)->app_id, a); }
static void h_output(void *d, struct zwlr_foreign_toplevel_handle_v1 *h, struct wl_output *o) {}

static void h_state(void *d, struct zwlr_foreign_toplevel_handle_v1 *h, struct wl_array *state)
{
    struct win *w = d;
    uint32_t *p;
    w->maximized = w->minimized = w->activated = w->fullscreen = 0;
    wl_array_for_each(p, state)
    {
        switch (*p) {
        case ZWLR_FOREIGN_TOPLEVEL_HANDLE_V1_STATE_MAXIMIZED: w->maximized = 1; break;
        case ZWLR_FOREIGN_TOPLEVEL_HANDLE_V1_STATE_MINIMIZED: w->minimized = 1; break;
        case ZWLR_FOREIGN_TOPLEVEL_HANDLE_V1_STATE_ACTIVATED: w->activated = 1; break;
        case ZWLR_FOREIGN_TOPLEVEL_HANDLE_V1_STATE_FULLSCREEN: w->fullscreen = 1; break;
        }
    }
}

static void h_done(void *d, struct zwlr_foreign_toplevel_handle_v1 *h) { emit(d); }

static void h_closed(void *d, struct zwlr_foreign_toplevel_handle_v1 *h)
{
    struct win *w = d, **pp;
    printf("{\"id\":%d,\"closed\":true}\n", w->id);
    fflush(stdout);
    for (pp = &wins; *pp; pp = &(*pp)->next) {
        if (*pp == w) {
            *pp = w->next;
            break;
        }
    }
    zwlr_foreign_toplevel_handle_v1_destroy(h);
    free(w->app_id);
    free(w->title);
    free(w);
}

static void h_parent(void *d, struct zwlr_foreign_toplevel_handle_v1 *h, struct zwlr_foreign_toplevel_handle_v1 *p) {}

static const struct zwlr_foreign_toplevel_handle_v1_listener handle_listener = {
    .title = h_title,
    .app_id = h_app_id,
    .output_enter = h_output,
    .output_leave = h_output,
    .state = h_state,
    .done = h_done,
    .closed = h_closed,
    .parent = h_parent,
};

static void m_toplevel(void *d, struct zwlr_foreign_toplevel_manager_v1 *m, struct zwlr_foreign_toplevel_handle_v1 *h)
{
    struct win *w = calloc(1, sizeof *w);
    w->id = next_id++;
    w->handle = h;
    w->next = wins;
    wins = w;
    zwlr_foreign_toplevel_handle_v1_add_listener(h, &handle_listener, w);
}

static void m_finished(void *d, struct zwlr_foreign_toplevel_manager_v1 *m) { exit(0); }

static const struct zwlr_foreign_toplevel_manager_v1_listener mgr_listener = {
    .toplevel = m_toplevel,
    .finished = m_finished,
};

static void reg_global(void *d, struct wl_registry *r, uint32_t name, const char *iface, uint32_t ver)
{
    if (!strcmp(iface, zwlr_foreign_toplevel_manager_v1_interface.name)) {
        mgr = wl_registry_bind(r, name, &zwlr_foreign_toplevel_manager_v1_interface, ver < 3 ? ver : 3);
        zwlr_foreign_toplevel_manager_v1_add_listener(mgr, &mgr_listener, NULL);
    } else if (!strcmp(iface, wl_seat_interface.name) && !seat) {
        seat = wl_registry_bind(r, name, &wl_seat_interface, 1);
    }
}

static void reg_remove(void *d, struct wl_registry *r, uint32_t name) {}

static const struct wl_registry_listener reg_listener = {reg_global, reg_remove};

static void command(char *line)
{
    char verb[24];
    int id;
    struct win *w;
    if (sscanf(line, "%23s %d", verb, &id) != 2)
        return;
    for (w = wins; w; w = w->next)
        if (w->id == id)
            break;
    if (!w)
        return;
    if (!strcmp(verb, "activate")) {
        if (w->minimized)
            zwlr_foreign_toplevel_handle_v1_unset_minimized(w->handle);
        if (seat)
            zwlr_foreign_toplevel_handle_v1_activate(w->handle, seat);
    } else if (!strcmp(verb, "close")) {
        zwlr_foreign_toplevel_handle_v1_close(w->handle);
    } else if (!strcmp(verb, "minimize")) {
        zwlr_foreign_toplevel_handle_v1_set_minimized(w->handle);
    } else if (!strcmp(verb, "unminimize")) {
        zwlr_foreign_toplevel_handle_v1_unset_minimized(w->handle);
    } else if (!strcmp(verb, "maximize")) {
        zwlr_foreign_toplevel_handle_v1_set_maximized(w->handle);
    } else if (!strcmp(verb, "unmaximize")) {
        zwlr_foreign_toplevel_handle_v1_unset_maximized(w->handle);
    }
}

int main(void)
{
    dpy = wl_display_connect(NULL);
    if (!dpy) {
        printf("{\"ev\":\"error\",\"msg\":\"cannot connect to the Wayland display\"}\n");
        return 2;
    }
    struct wl_registry *reg = wl_display_get_registry(dpy);
    wl_registry_add_listener(reg, &reg_listener, NULL);
    wl_display_roundtrip(dpy);
    if (!mgr) {
        printf("{\"ev\":\"error\",\"msg\":\"the compositor has no wlr-foreign-toplevel-management\"}\n");
        return 2;
    }
    wl_display_roundtrip(dpy);
    printf("{\"ev\":\"ready\"}\n");
    fflush(stdout);

    char buf[512];
    size_t len = 0;
    for (;;) {
        while (wl_display_prepare_read(dpy) != 0)
            wl_display_dispatch_pending(dpy);
        if (wl_display_flush(dpy) < 0 && errno != EAGAIN) {
            wl_display_cancel_read(dpy);
            return 1;
        }
        struct pollfd fds[2] = {{wl_display_get_fd(dpy), POLLIN, 0}, {STDIN_FILENO, POLLIN, 0}};
        int r = poll(fds, 2, -1);
        if (r < 0 && errno != EINTR) {
            wl_display_cancel_read(dpy);
            return 1;
        }
        if (r > 0 && (fds[0].revents & (POLLIN | POLLERR | POLLHUP))) {
            if (wl_display_read_events(dpy) < 0)
                return 1;
        } else {
            wl_display_cancel_read(dpy);
        }
        if (wl_display_dispatch_pending(dpy) < 0)
            return 1;
        if (r > 0 && (fds[1].revents & POLLIN)) {
            ssize_t n = read(STDIN_FILENO, buf + len, sizeof buf - 1 - len);
            if (n <= 0)
                return 0;                     /* the shell went away */
            len += (size_t)n;
            char *nl;
            buf[len] = 0;
            while ((nl = memchr(buf, '\n', len))) {
                *nl = 0;
                command(buf);
                len -= (size_t)(nl + 1 - buf);
                memmove(buf, nl + 1, len);
                buf[len] = 0;
            }
            if (len >= sizeof buf - 1)
                len = 0;
        } else if (r > 0 && (fds[1].revents & (POLLHUP | POLLERR))) {
            return 0;
        }
    }
}

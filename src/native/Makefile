# Native helpers of the AVYX shell. Used by the Yocto recipe (cross build) and by the UI-preview CI job.
CC ?= gcc
PKG_CONFIG ?= pkg-config
WAYLAND_SCANNER ?= wayland-scanner
BINDIR ?= /usr/bin
PROTO = wlr-foreign-toplevel-management-unstable-v1
CFLAGS ?= -O2

all: avyx-wm

$(PROTO)-client-protocol.h: $(PROTO).xml
	$(WAYLAND_SCANNER) client-header $< $@

$(PROTO)-protocol.c: $(PROTO).xml
	$(WAYLAND_SCANNER) private-code $< $@

avyx-wm: avyx-wm.c $(PROTO)-protocol.c $(PROTO)-client-protocol.h
	$(CC) $(CFLAGS) $(LDFLAGS) -Wall -o $@ avyx-wm.c $(PROTO)-protocol.c $$($(PKG_CONFIG) --cflags --libs wayland-client)

install: avyx-wm
	install -D -m 0755 avyx-wm $(DESTDIR)$(BINDIR)/avyx-wm

clean:
	rm -f avyx-wm $(PROTO)-client-protocol.h $(PROTO)-protocol.c

.PHONY: all install clean

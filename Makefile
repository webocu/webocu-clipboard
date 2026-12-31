# =============================================================================
#  WebOCU Clipboard - Copy, Paste and text from a phone in the on-screen keyboard of webOS TV, a native webOS app
#  (Rust + SDL2, a C library for the keyboard). Everything runs in the build container: docker and
#  make are all the host needs.
#
#  make                      list the targets
#  make build                desktop binary + TV binary + keyboard library + ipk -> dist/
#  make check                lint + tests + ARM build + keyboard library + ipk
#  make shot STATE=on CLIP=long   simulator screenshot -> build/shot.png (no TV)
#  make shot QR=http://192.168.1.98:11011/        the QR window -> build/shot.png
#  make lg-check LG=<qml dir> LG_SH=<maliit-server.sh>   the keyboard change on a TV's own files
#  make tv-add TV=ip         bind the TV once (asks for root's password); the TV targets need no TV= after
#  make deploy               install + launch on the TV
#  make tv-info              what the TV has (read only)
#  make clean | distclean | purge
#
#  Where things are:
#    target/        cargo builds (desktop and ARM)
#    dist/          the ipk
#    build/         SDL-webOS (sdl, sdl-src, sdl-build), the keyboard library (hook, hook-test), the
#                   crate cache (cargo), the package staging (pkg), the TV's known_hosts, lg-check's
#                   copies, screenshots and logs
#    fixtures/      the TV's fonts for the simulator (make tv-fixtures)
#    the Docker volume webocu-clipboard-home   the bound TV: ares-setup-device's profile, the
#                   password with it ($HOME of the TV targets; make purge removes it)
#
#  Variables: TV_NAME=tv (the bound TV to use)  TV=<address> TV_PASS=<password>, which work without
#             tv-add as well  TV_USER=root TV_PORT=22 (tv-add)
#             KEYS, PREFS, NOROOT=1, STATE=on|off|unsupported|foreign, CLIP=text|long|empty, QR=<link>
#             (the QR window) (shot, sim)  K (tv-key)  LG, LG_SH, TRIED (lg-check)
# =============================================================================

SHELL := sh
.DEFAULT_GOAL := help
.DELETE_ON_ERROR:

ROOT     := $(patsubst %/,%,$(dir $(abspath $(lastword $(MAKEFILE_LIST)))))
IMAGE    := webocu-clipboard-build:1
APP_ID   := webocu.clipboard
BIN      := webocu-clipboard
VERSION  := $(shell sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
ARM      := armv7-unknown-linux-gnueabi
ARM_BIN  := target/$(ARM)/release/$(BIN)
HOST_BIN := target/release/$(BIN)
SDL_SO   := build/sdl/lib/libSDL2-2.0.so.0
HOOK     := build/hook/libclipkbd.so
IPK      := dist/$(APP_ID)_$(VERSION)_arm.ipk
STAMPS   := build/.stamps

UID_GID  := $(shell id -u):$(shell id -g)
TTY      := $(shell [ -t 0 ] && echo -it)
NDK      := /opt/arm-webos-linux-gnueabi_sdk-buildroot

# The TV. make tv-add binds it once: ares-setup-device keeps its address, user, port and password in
# this project's own volume, VOL_HOME, which the TV targets mount as $HOME and tools/tv.sh reads.
# TV= (an address that is not bound) and TV_PASS= still work on their own; TV_PASS is handed to
# sshpass through the environment, never the command line.
TV       ?=
TV_NAME  ?=
TV_USER  ?= root
TV_PORT  ?= 22
TV_PASS  ?=
VOL_HOME ?= webocu-clipboard-home
DEVICE    = $(or $(TV_NAME),tv)
JAIL_LOG := /var/palm/jail/$(APP_ID)/tmp/$(BIN).log

# Target options.
KEYS     ?=
PREFS    ?=
NOROOT   ?=
STATE    ?=
CLIP     ?=
QR       ?=
K        ?= DOWN
LG       ?=
LG_SH    ?=
TRIED    ?=

# A command in the build container, as the host user, with the repo at the same path. The host's
# ~/.ssh and passwd are mounted read only so ssh finds the user and the keys; the known hosts live
# in build/. $HOME is /tmp, and VOL_HOME for the TV targets (TV_TARGETS, below).
HOME_IN    := /tmp
HOME_MOUNT :=
RUN = docker run --rm $(TTY) $(EXTRA) --user $(UID_GID) \
	-v $(ROOT):$(ROOT) -w $(ROOT) \
	-e CARGO_HOME=$(ROOT)/build/cargo -e HOME=$(HOME_IN) $(HOME_MOUNT) \
	-v /etc/passwd:/etc/passwd:ro -v /etc/group:/etc/group:ro \
	$(if $(wildcard $(HOME)/.ssh),-v $(HOME)/.ssh:$(HOME)/.ssh:ro) \
	-e TV=$(TV) -e TV_NAME=$(TV_NAME) -e TV_USER=$(TV_USER) -e TV_PORT=$(TV_PORT) $(if $(TV_PASS),-e SSHPASS) \
	-e APP_ID=$(APP_ID) -e BIN=$(BIN) \
	$(IMAGE)
export SSHPASS = $(TV_PASS)

# The cleaning targets remove as root in the container (build/ holds root-owned files), or on the
# host when there is no image.
ASROOT = $(if $(shell docker image inspect $(IMAGE) >/dev/null 2>&1 && echo y),\
	docker run --rm -v $(ROOT):$(ROOT) -w $(ROOT) $(IMAGE))

CARGO_ARM = env CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_LINKER=$(ROOT)/tools/arm-gcc \
	SDL_LIB=$(ROOT)/build/sdl/lib cargo
OBJDUMP = $(NDK)/bin/arm-webos-linux-gnueabi-objdump
READELF = $(NDK)/bin/arm-webos-linux-gnueabi-readelf
# The simulator: fonts from fixtures/ (make tv-fixtures) when there are some, else the image's.
SIM_ARGS = --sim $(if $(wildcard fixtures/fs),fixtures,sample) $(if $(NOROOT),--noroot) $(if $(STATE),--state $(STATE)) \
	$(if $(CLIP),--clip $(CLIP)) $(if $(QR),--qr $(QR))

.PHONY: arm build check clean deploy distclean fmt glyphs help hook host icons image ipk lg-check lint purge sdl \
	shell shot sim test tv-add tv-close tv-fixtures tv-home tv-info tv-install tv-key tv-launch tv-list \
	tv-log tv-remove tv-shot tv-state tv-uninstall

help: ## this list
	@grep -hE '^(# --- |[a-z][a-zA-Z0-9_-]*:.*## )' $(MAKEFILE_LIST) | awk -F':.*## ' \
		'/^# --- / { sub(/^# --- /, ""); sub(/ -+$$/, ""); printf "\n\033[4m%s\033[0m\n", $$0; next } \
		{ printf "  \033[1m%-14s\033[0m %s\n", $$1, $$2 }'

# --- environment -------------------------------------------------------------------------------

image: $(STAMPS)/image ## build the Docker image (NDK, Rust, SDL dev libraries, busybox, qmllint; once)
$(STAMPS)/image: tools/Dockerfile
	docker build -t $(IMAGE) tools
	@mkdir -p $(STAMPS) && touch $@

shell: | $(STAMPS)/image ## a shell in the build container
	$(RUN) bash

# --- build -------------------------------------------------------------------------------------

arm: $(SDL_SO) | $(STAMPS)/image ## the TV binary (checks: no ARMv6 p15 barrier, NEEDED list, RPATH)
	$(RUN) sh -c '$(CARGO_ARM) build --release --target $(ARM) && \
	  ! $(OBJDUMP) -d $(ARM_BIN) | grep -q "p15," && \
	  $(READELF) -d $(ARM_BIN) | grep -E "NEEDED|RPATH|RUNPATH"'

build: host ipk ## the desktop binary, the TV binary, the keyboard library and the package -> dist/

check: lint test arm ipk ## everything a change needs before it goes to the TV

hook: $(HOOK) ## the keyboard's library for the TV (soft-float, libc and libdl only) -> build/hook
$(HOOK): tools/build-hook.sh helpers/src/clipkbd.c $(STAMPS)/image
	$(RUN) sh tools/build-hook.sh

fmt: | $(STAMPS)/image ## rustfmt the sources
	$(RUN) cargo fmt

host: | $(STAMPS)/image ## the desktop (simulator) binary
	$(RUN) cargo build --release

ipk: arm $(HOOK) ## the package -> dist/
	$(RUN) sh tools/package.sh $(ARM_BIN) $(SDL_SO) $(HOOK) $(VERSION)

lint: | $(STAMPS)/image ## rustfmt, clippy (desktop + ARM), sh -n on the scripts
	$(RUN) sh -c 'cargo fmt --check && cargo clippy --release --all-targets -- -D warnings && \
	  for f in pkg/scripts/*.sh tools/*.sh; do sh -n "$$f" && busybox sh -n "$$f" || exit 1; done'
	$(MAKE) --no-print-directory sdl
	$(RUN) $(CARGO_ARM) clippy --release --target $(ARM) -- -D warnings

sdl: $(SDL_SO) ## SDL-webOS 2.30.12 for the TV, with tools/sdl-webos-clipboard.patch -> build/sdl
$(SDL_SO): tools/build-sdl.sh tools/sdl-webos-clipboard.patch | $(STAMPS)/image
	$(RUN) sh tools/build-sdl.sh

test: | $(STAMPS)/image ## unit tests (desktop), the keyboard library's (x86), the root script's under busybox sh and dash
	$(RUN) sh -c 'cargo test --release && sh tools/hook-test.sh && for t in tools/test-*.sh; do [ -f "$$t" ] || continue; \
	  sh "$$t" "busybox sh" && sh "$$t" dash || exit 1; done'

# The keyboard change on a TV's own QML files, copied off the TV beforehand (never part of this repo):
# every anchor met, qmllint clean, the md5 set for KNOWN; TRIED=<qml dir> shows the difference from a
# change already tried on a TV. Only here, not in CI: the files are LG's.
lg-check: private EXTRA = $(foreach d,$(sort $(abspath $(LG) $(dir $(LG_SH)) $(TRIED))),-v $(d):$(d):ro)
lg-check: host ## the keyboard change tried on a TV's files: LG=<qml dir> LG_SH=<maliit-server.sh> [TRIED=<qml dir>]
	@[ -n "$(LG)" ] && [ -n "$(LG_SH)" ] || { echo "usage: make lg-check LG=<qml dir> LG_SH=<maliit-server.sh> [TRIED=<qml dir>]" >&2; exit 2; }
	$(RUN) sh tools/lg-check.sh $(HOST_BIN) $(abspath $(LG)) $(abspath $(LG_SH)) $(if $(TRIED),$(abspath $(TRIED)))

# --- desktop -----------------------------------------------------------------------------------
# The simulator: the app on the desktop, the TV played by made-up answers (NOROOT=1: no root either).

shot: host ## simulator screenshot after KEYS (U D L R O B, W=timers+workers' replies, M<x>,<y> C=pointer, T<ms>) -> build/shot.png
	$(RUN) env SDL_VIDEODRIVER=offscreen SDL_RENDER_DRIVER=software \
	  $(HOST_BIN) $(SIM_ARGS) $(if $(PREFS),--prefs $(PREFS)) --shot build/shot.png $(KEYS)

sim: private EXTRA = -e DISPLAY -e WAYLAND_DISPLAY -e XDG_RUNTIME_DIR \
	-v /tmp/.X11-unix:/tmp/.X11-unix $(if $(wildcard /mnt/wslg),-v /mnt/wslg:/mnt/wslg)
sim: host ## the app in a desktop window (arrows, Enter, Esc = Back, R = relaunch, 1-4 = the keyboard's states, 5-7 = clipboards)
	$(RUN) $(HOST_BIN) $(SIM_ARGS) --prefs $(if $(PREFS),$(PREFS),build/sim-clipboard.json)

# --- assets ------------------------------------------------------------------------------------

glyphs: | $(STAMPS)/image ## re-render assets/icon-*.png from assets/svg (80px, white)
	@mkdir -p build
	$(RUN) sh tools/glyphs.sh

icons: | $(STAMPS)/image ## re-draw pkg/icon.png (80px) and pkg/largeIcon.png (130px)
	$(RUN) python3 -I tools/icons.py

# --- TV ----------------------------------------------------------------------------------------
# Over ssh as TV_USER (tools/tv.sh), to the TV bound with tv-add, or TV= and TV_PASS=. tv-fixtures,
# tv-info, tv-log and tv-state only read; tv-add, tv-list and tv-remove only touch VOL_HOME; the
# others change the TV.

TV_TARGETS := deploy tv-add tv-close tv-fixtures tv-info tv-install tv-key tv-launch tv-list tv-log \
	tv-remove tv-shot tv-state tv-uninstall
$(TV_TARGETS): private HOME_IN := /home/tv
$(TV_TARGETS): private HOME_MOUNT := -v $(VOL_HOME):/home/tv

# A new volume belongs to root: hand it to the host user.
tv-home: | $(STAMPS)/image
	@docker run --rm -v $(VOL_HOME):/v $(IMAGE) sh -c 'chown $(UID_GID) /v && chmod 700 /v'

tv-add: | tv-home ## bind the TV once: TV=<address> [TV_NAME=tv TV_USER=root TV_PORT=22], asks for the password
	@[ -n "$(TV)" ] || { echo "usage: make tv-add TV=<address> [TV_NAME=tv] [TV_USER=root] [TV_PORT=22]" >&2; exit 2; }
	$(RUN) env TV_NAME=$(DEVICE) sh tools/tv.sh bind
	$(RUN) env TV_NAME=$(DEVICE) sh tools/tv.sh check

tv-list: | tv-home ## the bound TVs (no passwords)
	$(RUN) ares-setup-device --list

tv-remove: | tv-home ## forget a bound TV, TV_NAME=<name> (default tv); the TV itself is not touched
	$(RUN) ares-setup-device --remove $(DEVICE)

deploy: ipk | tv-home ## build, close, install + launch the ipk
	$(RUN) sh tools/tv.sh install $(IPK) build/pkg/$(APP_ID)/$(BIN)
	$(RUN) sh tools/tv.sh launch '{}'

tv-close: | tv-home ## close the app
	$(RUN) sh tools/tv.sh close

tv-fixtures: | tv-home ## LG's fonts -> fixtures/ for the simulator (read only)
	$(RUN) sh tools/tv.sh fixtures

tv-info: | tv-home ## what the TV has: firmware, fonts, libraries, jail, app manager (read only)
	$(RUN) sh tools/tv.sh info

tv-install: | tv-home ## install the ipk in dist/ without building
	$(RUN) sh tools/tv.sh install $(IPK) build/pkg/$(APP_ID)/$(BIN)

tv-key: | tv-home ## press a remote key K=UP|DOWN|LEFT|RIGHT|ENTER|BACK|EXIT|HOME
	$(RUN) sh tools/tv.sh key $(K)

tv-launch: | tv-home ## start the app, or bring the running one back (relaunch)
	$(RUN) sh tools/tv.sh launch '{}'

tv-log: | tv-home ## the app's log, clipboard.log, the service's and the keyboard library's logs on the TV (read only)
	$(RUN) sh tools/tv.sh log $(JAIL_LOG)

tv-shot: | tv-home ## screenshot of the TV -> build/tv.jpg (writes a file in the TV's /tmp)
	$(RUN) sh tools/tv.sh shot build/tv.jpg

tv-state: | tv-home ## the foreground app, the power state and our process's memory (read only)
	$(RUN) sh tools/tv.sh state

tv-uninstall: | tv-home ## remove the app from the TV
	$(RUN) sh tools/tv.sh uninstall

# --- cleaning ----------------------------------------------------------------------------------

clean: ## remove target/, dist/, build/pkg, build/hook and build/'s loose files (keeps SDL, the crate cache, fixtures/)
	$(ASROOT) rm -rf target dist
	[ ! -d build ] || $(ASROOT) find build -mindepth 1 -maxdepth 1 \
		! -name .stamps ! -name cargo ! -name known_hosts ! -name 'sdl' ! -name 'sdl-*' -exec rm -rf {} +

distclean: clean ## also all of build/ (SDL-webOS and the crate cache are rebuilt on the next make)
	$(ASROOT) rm -rf build

purge: distclean ## also fixtures/, the Docker image and the bound TV (the volume VOL_HOME)
	$(ASROOT) rm -rf fixtures
	-docker image rm $(IMAGE)
	-docker volume rm $(VOL_HOME)

/*
 * clipkbd: LD_PRELOAD library for MaliitServer, LG's on-screen keyboard (WebOCU Clipboard).
 *
 * It keeps the text of the focused field in $CLIPKBD_DIR/field.txt, where the keyboard's Copy button reads it.
 * scripts/clipboard.sh starts MaliitServer with this library and CLIPKBD_DIR=/tmp/<app id>.
 * The text comes from one of two places:
 *  - surrounding_text: the field's own text, sent by the app (Chromium does; SDL-webOS never does). The
 *    keyboard gets it as the Wayland event input_method_context.surrounding_text(text, cursor, anchor).
 *  - the shadow: what the keyboard itself sent into the field in this context (commit_string, Backspace,
 *    arrows, Clear all), replayed on a copy. It is used while the app has sent no surrounding_text.
 *
 * How: MaliitServer calls wl_proxy_add_listener() for every new input_method_context. This library defines
 * that function first; for such a context it hands libwayland a copy of the listener table in which
 * surrounding_text, content_type and commit go through this library first, then to the keyboard.
 * The keyboard's requests go out through wl_proxy_marshal(), which this library also defines: it reads the
 * arguments as libwayland does and passes them on with wl_proxy_marshal_array_constructor(), noting those
 * sent on the current context on the way.
 *
 * field.txt is empty while the field's content_type is unknown, for fields marked hidden, sensitive or
 * password, and once the keyboard closes (the context's destroy). hook.log beside it gets the events and
 * sizes, never the text.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define DEFAULT_DIR "/tmp/webocu.clipboard"
#define LOG_MAX   (64 * 1024)
#define SHADOW_MAX 8192                  /* bytes; the service keeps clipLimit (4096) of them */
#define MAX_ARGS  20                     /* WL_CLOSURE_MAX_ARGS in libwayland */

/* text_model / input_method content hints and purposes (Weston's text protocol, which webOS follows) */
#define HINT_HIDDEN_TEXT    0x40
#define HINT_SENSITIVE_DATA 0x80
#define PURPOSE_PASSWORD    8

/* input_method_context requests, found by name in libwayland-webos-client's interface */
enum { R_DESTROY, R_COMMIT_STRING, R_PREEDIT_STRING, R_DELETE_SURROUNDING, R_CURSOR_POSITION, R_KEYSYM, R_KEY, R_COUNT };
static const char *const req_names[R_COUNT] = {
	"destroy", "commit_string", "preedit_string", "delete_surrounding_text", "cursor_position", "keysym", "key",
};

/* keysyms the keyboard sends for editing keys (X11 values) */
#define XK_BackSpace 0xff08
#define XK_Home      0xff50
#define XK_Left      0xff51
#define XK_Right     0xff53
#define XK_End       0xff57
#define XK_Delete    0xffff

struct wl_proxy;
struct wl_message {
	const char *name;
	const char *signature;
	const void **types;
};
struct wl_interface {
	const char *name;
	int version;
	int method_count;
	const struct wl_message *methods;
	int event_count;
	const struct wl_message *events;
};
union wl_argument {
	int32_t i;
	uint32_t u;
	int32_t f;
	const char *s;
	void *o;
	uint32_t n;
	void *a;
	int32_t h;
};

typedef void (*handler)(void);
typedef void (*surrounding_text_fn)(void *, struct wl_proxy *, const char *, uint32_t, uint32_t);
typedef void (*content_type_fn)(void *, struct wl_proxy *, uint32_t, uint32_t);
typedef void (*commit_fn)(void *, struct wl_proxy *);

static int (*real_add_listener)(struct wl_proxy *, handler *, void *);
static struct wl_proxy *(*real_marshal_array)(struct wl_proxy *, uint32_t, union wl_argument *, const struct wl_interface *);
static const char *(*get_class)(struct wl_proxy *);
static const struct wl_interface *ctx_interface;
static int ev_surrounding = -1, ev_content_type = -1, ev_commit = -1;
static int req_op[R_COUNT];
static int logged_load;
static char dir[256], field_path[300], field_tmp[300], log_path[300];

static surrounding_text_fn orig_surrounding;
static content_type_fn orig_content_type;
static commit_fn orig_commit;
/* MaliitServer passes the same table each time, so one copy serves every context. An older copy is
   never freed: a context made with it may still get events. */
static handler *last_orig, *last_mine;

/* the current context: one field at a time */
static struct wl_proxy *cur_ctx;
static int type_known, hidden;
static char *text;                       /* the last surrounding text, NULL until the app sends one */
static char shadow[SHADOW_MAX + 1];      /* what the keyboard sent into the field, replayed */
static size_t shadow_len, shadow_cur;    /* bytes; the cursor is always between characters */

static void hook_log(const char *fmt, ...)
{
	struct stat st;
	FILE *f;
	va_list ap;

	if (stat(log_path, &st) == 0 && st.st_size > LOG_MAX)
		return;
	f = fopen(log_path, "a");
	if (!f)
		return;
	va_start(ap, fmt);
	vfprintf(f, fmt, ap);
	va_end(ap);
	fputc('\n', f);
	fclose(f);
}

/* field.txt = the current field's text, or empty when it must not be kept */
static void save_field(const char *why)
{
	const char *out = "", *source = "none";
	size_t n;
	int fd;

	if (cur_ctx && type_known && !hidden) {
		out = text ? text : shadow;
		source = text ? "surrounding" : "shadow";
	}
	mkdir(dir, 0700);
	fd = open(field_tmp, O_WRONLY | O_CREAT | O_TRUNC, 0600);
	if (fd < 0) {
		hook_log("cannot write %s", field_tmp);
		return;
	}
	n = strlen(out);
	if (write(fd, out, n) != (ssize_t)n) {
		close(fd);
		hook_log("short write to %s", field_tmp);
		return;
	}
	close(fd);
	rename(field_tmp, field_path);
	hook_log("saved %zu bytes (%s, source %s)", n, why, source);
}

/* ---- the shadow: UTF-8, positions in bytes, moved one character at a time ---- */

static size_t prev_char(size_t at)
{
	while (at > 0 && (shadow[--at] & 0xc0) == 0x80)
		;
	return at;
}

static size_t next_char(size_t at)
{
	if (at < shadow_len)
		at++;
	while (at < shadow_len && (shadow[at] & 0xc0) == 0x80)
		at++;
	return at;
}

static void shadow_insert(const char *s)
{
	size_t n = strlen(s);

	if (shadow_len + n > SHADOW_MAX) {
		hook_log("shadow full: %zu bytes not added", n);
		return;
	}
	memmove(shadow + shadow_cur + n, shadow + shadow_cur, shadow_len - shadow_cur);
	memcpy(shadow + shadow_cur, s, n);
	shadow_len += n;
	shadow_cur += n;
	shadow[shadow_len] = 0;
}

static void shadow_delete(size_t from, size_t to)
{
	memmove(shadow + from, shadow + to, shadow_len - to);
	shadow_len -= to - from;
	shadow_cur = from;
	shadow[shadow_len] = 0;
}

static void shadow_clear(void)
{
	shadow_len = shadow_cur = 0;
	shadow[0] = 0;
}

/* delete_surrounding_text: `length` characters from `index` characters off the cursor; Clear all sends
   length UINT32_MAX (SDL-webOS turns that into SDL_SCANCODE_CLEAR) */
static void shadow_delete_surrounding(int32_t index, uint32_t length)
{
	size_t from = shadow_cur, to;
	uint32_t k;

	if (length == UINT32_MAX) {
		shadow_clear();
		return;
	}
	for (; index < 0 && from > 0; index++)
		from = prev_char(from);
	for (; index > 0 && from < shadow_len; index--)
		from = next_char(from);
	for (to = from, k = 0; k < length && to < shadow_len; k++)
		to = next_char(to);
	shadow_delete(from, to);
}

static const char *shadow_keysym(uint32_t sym)
{
	switch (sym) {
	case XK_BackSpace:
		if (shadow_cur > 0)
			shadow_delete(prev_char(shadow_cur), shadow_cur);
		return "BackSpace";
	case XK_Delete:
		if (shadow_cur < shadow_len)
			shadow_delete(shadow_cur, next_char(shadow_cur));
		return "Delete";
	case XK_Left:
		shadow_cur = prev_char(shadow_cur);
		return "Left";
	case XK_Right:
		shadow_cur = next_char(shadow_cur);
		return "Right";
	case XK_Home:
		shadow_cur = 0;
		return "Home";
	case XK_End:
		shadow_cur = shadow_len;
		return "End";
	}
	return NULL;
}

/* a request the keyboard sends on the current context */
static int request_kind(uint32_t opcode)
{
	int k;

	for (k = 0; k < R_COUNT; k++)
		if (req_op[k] == (int)opcode)
			return k;
	return -1;
}

static void on_request(uint32_t opcode, const union wl_argument *a)
{
	const char *name;

	switch (request_kind(opcode)) {
	case R_COMMIT_STRING:
		hook_log("commit_string: %zu bytes", strlen(a[1].s ? a[1].s : ""));
		if (a[1].s)
			shadow_insert(a[1].s);
		save_field("commit_string");
		break;
	case R_DELETE_SURROUNDING:
		hook_log("delete_surrounding_text: index %d, length %u", a[1].i, a[2].u);
		shadow_delete_surrounding(a[1].i, a[2].u);
		save_field("delete_surrounding_text");
		break;
	case R_KEYSYM:
		if (a[3].u != 1) {                  /* only the press edits */
			break;
		}
		name = shadow_keysym(a[2].u);
		hook_log("keysym %s", name ? name : "(other)");
		if (name)
			save_field("keysym");
		break;
	case R_PREEDIT_STRING:
		hook_log("preedit_string: %zu bytes (not in the shadow)", strlen(a[1].s ? a[1].s : ""));
		break;
	case R_CURSOR_POSITION:
		hook_log("cursor_position: %d, %d (not in the shadow)", a[1].i, a[2].i);
		break;
	case R_KEY:
		hook_log("key (not in the shadow)");
		break;
	case R_DESTROY:
		hook_log("destroy: the keyboard closed");
		cur_ctx = NULL;
		free(text);
		text = NULL;
		shadow_clear();
		save_field("destroy");
		break;
	}
}

static void on_surrounding_text(void *data, struct wl_proxy *ctx, const char *t, uint32_t cursor, uint32_t anchor)
{
	free(text);
	text = strdup(t ? t : "");
	hook_log("surrounding_text: %zu bytes, cursor %u, anchor %u", strlen(text), cursor, anchor);
	save_field("surrounding_text");
	if (orig_surrounding)
		orig_surrounding(data, ctx, t, cursor, anchor);
}

static void on_content_type(void *data, struct wl_proxy *ctx, uint32_t hint, uint32_t purpose)
{
	type_known = 1;
	hidden = (hint & (HINT_HIDDEN_TEXT | HINT_SENSITIVE_DATA)) || purpose == PURPOSE_PASSWORD;
	hook_log("content_type: hint 0x%x, purpose %u%s", hint, purpose, hidden ? " -> hidden, not saved" : "");
	save_field("content_type");
	if (orig_content_type)
		orig_content_type(data, ctx, hint, purpose);
}

static void on_commit(void *data, struct wl_proxy *ctx)
{
	hook_log("commit");
	save_field("commit");
	if (orig_commit)
		orig_commit(data, ctx);
}

static int find(const struct wl_message *list, int count, const char *name)
{
	int i;

	for (i = 0; i < count; i++)
		if (strcmp(list[i].name, name) == 0)
			return i;
	return -1;
}

static int event_index(const char *name)
{
	return find(ctx_interface->events, ctx_interface->event_count, name);
}

/* At load, before any code of MaliitServer runs: every library is mapped by then. */
__attribute__((constructor)) static void resolve(void)
{
	const char *d = getenv("CLIPKBD_DIR");
	int k;

	snprintf(dir, sizeof dir, "%s", d && *d ? d : DEFAULT_DIR);
	snprintf(field_path, sizeof field_path, "%s/field.txt", dir);
	snprintf(field_tmp, sizeof field_tmp, "%s/.field.tmp", dir);
	snprintf(log_path, sizeof log_path, "%s/hook.log", dir);
	for (k = 0; k < R_COUNT; k++)
		req_op[k] = -1;
	real_add_listener = (int (*)(struct wl_proxy *, handler *, void *))dlsym(RTLD_NEXT, "wl_proxy_add_listener");
	real_marshal_array = (struct wl_proxy *(*)(struct wl_proxy *, uint32_t, union wl_argument *,
						   const struct wl_interface *))
		dlsym(RTLD_NEXT, "wl_proxy_marshal_array_constructor");
	get_class = (const char *(*)(struct wl_proxy *))dlsym(RTLD_DEFAULT, "wl_proxy_get_class");
	ctx_interface = (const struct wl_interface *)dlsym(RTLD_DEFAULT, "input_method_context_interface");
	if (ctx_interface) {
		ev_surrounding = event_index("surrounding_text");
		ev_content_type = event_index("content_type");
		ev_commit = event_index("commit");
		for (k = 0; k < R_COUNT; k++)
			req_op[k] = find(ctx_interface->methods, ctx_interface->method_count, req_names[k]);
	}
}

/* The first line of hook.log, from the first Wayland call (other programs of the start script stay quiet). */
static void log_load(void)
{
	if (logged_load)
		return;
	logged_load = 1;
	mkdir(dir, 0700);
	hook_log("loaded into pid %d: add_listener %s, marshal_array %s, get_class %s, input_method_context %s "
		 "(%d events, %d requests), surrounding_text #%d, content_type #%d, commit #%d, commit_string #%d, "
		 "delete_surrounding_text #%d, keysym #%d, destroy #%d",
		 (int)getpid(), real_add_listener ? "ok" : "MISSING", real_marshal_array ? "ok" : "MISSING",
		 get_class ? "ok" : "MISSING", ctx_interface ? "ok" : "MISSING",
		 ctx_interface ? ctx_interface->event_count : 0, ctx_interface ? ctx_interface->method_count : 0,
		 ev_surrounding, ev_content_type, ev_commit, req_op[R_COMMIT_STRING], req_op[R_DELETE_SURROUNDING],
		 req_op[R_KEYSYM], req_op[R_DESTROY]);
}

int wl_proxy_add_listener(struct wl_proxy *proxy, handler *implementation, void *data)
{
	log_load();
	if (!real_add_listener)
		return -1;
	if (ctx_interface && get_class && ev_surrounding >= 0 &&
	    strcmp(get_class(proxy), ctx_interface->name) == 0) {
		if (implementation != last_orig) {
			handler *mine = malloc(sizeof(handler) * ctx_interface->event_count);
			if (!mine)
				return real_add_listener(proxy, implementation, data);
			memcpy(mine, implementation, sizeof(handler) * ctx_interface->event_count);
			orig_surrounding = (surrounding_text_fn)implementation[ev_surrounding];
			mine[ev_surrounding] = (handler)on_surrounding_text;
			if (ev_content_type >= 0) {
				orig_content_type = (content_type_fn)implementation[ev_content_type];
				mine[ev_content_type] = (handler)on_content_type;
			}
			if (ev_commit >= 0) {
				orig_commit = (commit_fn)implementation[ev_commit];
				mine[ev_commit] = (handler)on_commit;
			}
			last_orig = implementation;
			last_mine = mine;
		}
		/* a new context: a new field, nothing known about it yet */
		cur_ctx = proxy;
		type_known = 0;
		hidden = 0;
		free(text);
		text = NULL;
		shadow_clear();
		hook_log("new input_method_context");
		save_field("new context");
		implementation = last_mine;
	}
	return real_add_listener(proxy, implementation, data);
}

/*
 * Every request of the process comes here: what libwayland's own wl_proxy_marshal does (the arguments
 * by the request's signature, then wl_proxy_marshal_array_constructor), with a look at those sent on the
 * current context. A proxy starts with libwayland's struct wl_object, whose first field is the interface.
 */
void wl_proxy_marshal(struct wl_proxy *proxy, uint32_t opcode, ...)
{
	const struct wl_interface *iface = *(const struct wl_interface *const *)proxy;
	const char *sig = iface->methods[opcode].signature;
	union wl_argument args[MAX_ARGS];
	va_list ap;
	int i = 0;

	va_start(ap, opcode);
	for (; *sig && i < MAX_ARGS; sig++) {
		switch (*sig) {
		case 'i': args[i++].i = va_arg(ap, int32_t); break;
		case 'u': args[i++].u = va_arg(ap, uint32_t); break;
		case 'f': args[i++].f = va_arg(ap, int32_t); break;
		case 's': args[i++].s = va_arg(ap, const char *); break;
		case 'o': args[i++].o = va_arg(ap, void *); break;
		case 'n': args[i++].o = va_arg(ap, void *); break;
		case 'a': args[i++].a = va_arg(ap, void *); break;
		case 'h': args[i++].h = va_arg(ap, int32_t); break;
		default: break;                     /* '?' and the version digits carry no argument */
		}
	}
	va_end(ap);

	if (proxy == cur_ctx)
		on_request(opcode, args);
	real_marshal_array(proxy, opcode, args, NULL);
}

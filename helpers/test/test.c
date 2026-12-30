/* x86 test of clipkbd: LD_PRELOAD=libclipkbd.so CLIPKBD_DIR=<empty folder>, over the fake libwayland (fakewl.c). */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct wl_interface;
union wl_argument { int32_t i; uint32_t u; int32_t f; const char *s; void *o; uint32_t n; void *a; int32_t h; };
struct wl_proxy { const struct wl_interface *interface; void (**impl)(void); void *data; };
int wl_proxy_add_listener(struct wl_proxy *, void (**)(void), void *);
void wl_proxy_marshal(struct wl_proxy *, uint32_t, ...);
extern const struct wl_interface input_method_context_interface, other_interface;
extern struct sent { struct wl_proxy *proxy; uint32_t opcode; union wl_argument args[20]; int calls; int via_marshal; } fake_sent;

typedef void (*surrounding_fn)(void *, struct wl_proxy *, const char *, uint32_t, uint32_t);
typedef void (*content_type_fn)(void *, struct wl_proxy *, uint32_t, uint32_t);
typedef void (*commit_fn)(void *, struct wl_proxy *);

static char seen[256];
static int fails;

static void k_surrounding(void *d, struct wl_proxy *p, const char *t, uint32_t c, uint32_t a)
{ (void)d; (void)p; (void)c; (void)a; snprintf(seen, sizeof seen, "%s", t); }
static void k_content_type(void *d, struct wl_proxy *p, uint32_t h, uint32_t u)
{ (void)d; (void)p; snprintf(seen, sizeof seen, "type %u %u", h, u); }
static void k_commit(void *d, struct wl_proxy *p) { (void)d; (void)p; snprintf(seen, sizeof seen, "commit"); }
static void k_other(void) {}

static void (*keyboard[8])(void) = {
	(void (*)(void))k_surrounding, k_other, (void (*)(void))k_content_type, k_other,
	k_other, (void (*)(void))k_commit, k_other, k_other,
};

static const char *field(void)
{
	static char buf[4096], path[300];
	FILE *f;
	snprintf(path, sizeof path, "%s/field.txt", getenv("CLIPKBD_DIR"));
	f = fopen(path, "r");
	size_t n = 0;
	if (f) { n = fread(buf, 1, sizeof buf - 1, f); fclose(f); }
	buf[n] = 0;
	return f ? buf : "<no file>";
}

static void expect(const char *what, const char *got, const char *want)
{
	int ok = strcmp(got, want) == 0;
	printf("%s %-62s %s\n", ok ? "ok  " : "FAIL", what, ok ? "" : got);
	fails += !ok;
}

static const char *yes(int ok) { return ok ? "yes" : "no"; }

/* the keyboard's requests on a context, as MaliitServer's inline protocol functions send them */
static void commit_string(struct wl_proxy *c, const char *s) { wl_proxy_marshal(c, 1, 1u, s); }
static void delete_surrounding(struct wl_proxy *c, int32_t i, uint32_t n) { wl_proxy_marshal(c, 5, 1u, i, n); }
static void keysym(struct wl_proxy *c, uint32_t sym, uint32_t state) { wl_proxy_marshal(c, 8, 1u, 0u, sym, state, 0u); }
static void press(struct wl_proxy *c, uint32_t sym) { keysym(c, sym, 1); keysym(c, sym, 0); }

int main(void)
{
	struct wl_proxy ctx = { &input_method_context_interface, 0, 0 }, other = { &other_interface, 0, 0 };
	int obj, arr;

	/* E4: the field's own text (surrounding_text) */
	wl_proxy_add_listener(&other, keyboard, 0);
	expect("other interfaces keep the keyboard's table", other.impl == keyboard ? "same" : "changed", "same");

	wl_proxy_add_listener(&ctx, keyboard, 0);
	expect("input_method_context gets the library's table", ctx.impl != keyboard ? "changed" : "same", "changed");
	expect("a new context empties field.txt", field(), "");

	((surrounding_fn)ctx.impl[0])(0, &ctx, "hello", 5, 5);
	expect("the keyboard still gets surrounding_text", seen, "hello");
	expect("text before content_type is not saved", field(), "");

	((content_type_fn)ctx.impl[2])(0, &ctx, 7, 0);
	expect("the keyboard still gets content_type", seen, "type 7 0");
	expect("content_type of a plain field saves the text", field(), "hello");

	((surrounding_fn)ctx.impl[0])(0, &ctx, "hello, мир 😀", 18, 18);
	expect("every change is saved (UTF-8 as is)", field(), "hello, мир 😀");

	((commit_fn)ctx.impl[5])(0, &ctx);
	expect("the keyboard still gets commit", seen, "commit");

	commit_string(&ctx, "typed");
	expect("surrounding_text wins over the shadow", field(), "hello, мир 😀");

	wl_proxy_add_listener(&ctx, keyboard, 0);
	expect("the next field starts empty", field(), "");
	((content_type_fn)ctx.impl[2])(0, &ctx, 0x80, 0);
	((surrounding_fn)ctx.impl[0])(0, &ctx, "secret", 6, 6);
	expect("the keyboard gets a sensitive field's text", seen, "secret");
	expect("a sensitive field (hint 0x80) is not saved", field(), "");
	commit_string(&ctx, "secret2");
	expect("... nor its shadow", field(), "");

	wl_proxy_add_listener(&ctx, keyboard, 0);
	((content_type_fn)ctx.impl[2])(0, &ctx, 0, 8);
	((surrounding_fn)ctx.impl[0])(0, &ctx, "pass", 4, 4);
	expect("a password field (purpose 8) is not saved", field(), "");

	wl_proxy_add_listener(&ctx, keyboard, 0);
	((content_type_fn)ctx.impl[2])(0, &ctx, 0x40, 0);
	((surrounding_fn)ctx.impl[0])(0, &ctx, "hidden", 6, 6);
	expect("a hidden-text field (hint 0x40) is not saved", field(), "");

	/* E5: requests pass through unchanged */
	fake_sent.calls = 0;
	wl_proxy_marshal(&other, 0, (int32_t)-5, 7u, (int32_t)256, "str", (void *)&obj, (void *)&arr, (int32_t)9, (void *)0);
	expect("a request of another interface reaches the compositor once", fake_sent.calls == 1 ? "yes" : "no", "yes");
	expect("... with every argument as sent (i u f s o a h n)",
	       yes(fake_sent.proxy == &other && fake_sent.opcode == 0 && fake_sent.args[0].i == -5 &&
		   fake_sent.args[1].u == 7 && fake_sent.args[2].f == 256 && strcmp(fake_sent.args[3].s, "str") == 0 &&
		   fake_sent.args[4].o == &obj && fake_sent.args[5].a == &arr && fake_sent.args[6].h == 9 &&
		   fake_sent.args[7].o == 0), "yes");
	wl_proxy_marshal(&other, 1, (const char *)0, (void *)&obj);
	expect("... '?' and a version digit carry no argument",
	       yes(fake_sent.opcode == 1 && fake_sent.args[0].s == 0 && fake_sent.args[1].o == &obj), "yes");
	expect("libwayland's own wl_proxy_marshal is never reached", yes(fake_sent.via_marshal == 0), "yes");

	/* E5: an SDL field: content_type DEFAULT, never a surrounding_text */
	wl_proxy_add_listener(&ctx, keyboard, 0);
	((content_type_fn)ctx.impl[2])(0, &ctx, 7, 0);
	commit_string(&ctx, "abc");
	expect("commit_string reaches the compositor as sent",
	       yes(fake_sent.proxy == &ctx && fake_sent.opcode == 1 && fake_sent.args[0].u == 1 &&
		   strcmp(fake_sent.args[1].s, "abc") == 0), "yes");
	expect("the shadow keeps what the keyboard typed", field(), "abc");
	commit_string(&ctx, "де");
	expect("... in UTF-8", field(), "abcде");
	press(&ctx, 0xff08);
	expect("BackSpace deletes a whole character (press only)", field(), "abcд");
	press(&ctx, 0xff51);
	press(&ctx, 0xff51);
	commit_string(&ctx, "X");
	expect("Left moves by characters, text goes in at the cursor", field(), "abXcд");
	press(&ctx, 0xff57);
	commit_string(&ctx, "!");
	expect("End", field(), "abXcд!");
	press(&ctx, 0xff50);
	press(&ctx, 0xffff);
	expect("Home, Delete", field(), "bXcд!");
	press(&ctx, 0xff53);
	press(&ctx, 0xff53);
	press(&ctx, 0xff53);
	commit_string(&ctx, "-");
	expect("Right", field(), "bXc-д!");
	delete_surrounding(&ctx, -2, 2);
	expect("delete_surrounding_text -2, 2: the two before the cursor", field(), "bXд!");
	delete_surrounding(&ctx, -2, UINT32_MAX);
	expect("Clear all (length UINT32_MAX) empties it", field(), "");
	commit_string(&ctx, "привет");
	expect("typing after Clear all", field(), "привет");
	wl_proxy_marshal(&ctx, 0);
	expect("destroy reaches the compositor", yes(fake_sent.proxy == &ctx && fake_sent.opcode == 0), "yes");
	expect("destroy (the keyboard closed) empties field.txt", field(), "");
	commit_string(&ctx, "late");
	expect("nothing is kept after destroy", field(), "");

	printf(fails ? "\n%d FAILED\n" : "\nall passed\n", fails);
	return fails != 0;
}

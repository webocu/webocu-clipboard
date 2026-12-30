/* A stand-in for libwayland-client and libwayland-webos-client, for the x86 test of clipkbd. */
#include <stdint.h>
#include <string.h>

struct wl_message { const char *name; const char *signature; const void **types; };
struct wl_interface {
	const char *name; int version;
	int method_count; const struct wl_message *methods;
	int event_count; const struct wl_message *events;
};
union wl_argument { int32_t i; uint32_t u; int32_t f; const char *s; void *o; uint32_t n; void *a; int32_t h; };
/* like libwayland: a proxy starts with struct wl_object, whose first field is the interface */
struct wl_proxy { const struct wl_interface *interface; void (**impl)(void); void *data; };

/* input_method_context as libwayland-webos-client.so.1 on the TV declares it */
static const struct wl_message ctx_requests[] = {
	{ "destroy", "", 0 }, { "commit_string", "us", 0 }, { "preedit_string", "uss", 0 },
	{ "preedit_styling", "uuuu", 0 }, { "preedit_cursor", "ui", 0 }, { "delete_surrounding_text", "uiu", 0 },
	{ "cursor_position", "uii", 0 }, { "modifiers_map", "a", 0 }, { "keysym", "uuuuu", 0 },
	{ "grab_keyboard", "n", 0 }, { "key", "uuuu", 0 }, { "modifiers", "uuuuu", 0 },
};
static const struct wl_message ctx_events[] = {
	{ "surrounding_text", "suu", 0 }, { "reset", "u", 0 }, { "content_type", "uu", 0 },
	{ "enter_key_type", "u", 0 }, { "invoke_action", "uu", 0 }, { "commit", "", 0 },
	{ "max_text_length", "u", 0 }, { "platform_data", "s", 0 },
};
const struct wl_interface input_method_context_interface = { "input_method_context", 1, 12, ctx_requests, 8, ctx_events };

/* another interface with every argument type, '?' and a version digit */
static const struct wl_message other_requests[] = {
	{ "all", "iufsoahn", 0 }, { "since_2", "2?s?o", 0 },
};
const struct wl_interface other_interface = { "other", 2, 2, other_requests, 0, 0 };

/* what reached "the compositor": the last request sent */
struct sent { struct wl_proxy *proxy; uint32_t opcode; union wl_argument args[20]; int calls; int via_marshal; } fake_sent;

int wl_proxy_add_listener(struct wl_proxy *p, void (**impl)(void), void *data)
{
	p->impl = impl;
	p->data = data;
	return 0;
}

const char *wl_proxy_get_class(struct wl_proxy *p)
{
	return p->interface->name;
}

struct wl_proxy *wl_proxy_marshal_array_constructor(struct wl_proxy *p, uint32_t opcode, union wl_argument *args,
						    const struct wl_interface *iface)
{
	(void)iface;
	fake_sent.proxy = p;
	fake_sent.opcode = opcode;
	memcpy(fake_sent.args, args, sizeof fake_sent.args);
	fake_sent.calls++;
	return 0;
}

/* libwayland's own; with clipkbd preloaded it is never reached */
void wl_proxy_marshal(struct wl_proxy *p, uint32_t opcode, ...)
{
	(void)p;
	(void)opcode;
	fake_sent.via_marshal++;
}

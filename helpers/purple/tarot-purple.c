/* SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Chat accounts for Tarot's Messages, through libpurple. It is a program of its own
 * because libpurple is GPL; Tarot's phone service talks to it in JSON lines.
 *
 * Asked on standard input, one object a line:
 *   {"ask":"protocols"}
 *   {"ask":"accounts"}
 *   {"ask":"add","protocol":"prpl-jabber","user":"ann@example.org","password":"...","options":{"port":5222}}
 *   {"ask":"remove","protocol":"prpl-jabber","user":"ann@example.org"}
 *   {"ask":"send","protocol":"prpl-jabber","user":"ann@example.org","to":"jun@example.org","text":"Hi"}
 * Told on standard output: {"event":"protocols"|"accounts"|"account"|"message"|"sent"|"question"|"error",...}
 */
#include <glib.h>
#include <json-glib/json-glib.h>
#include <purple.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#define UI "tarot"

static int handle;

/* Events go out as single lines, so a reader never sees half of one. */
static void tell(JsonBuilder *builder)
{
    JsonNode *root = json_builder_get_root(builder);
    gchar *text = json_to_string(root, FALSE);
    fprintf(stdout, "%s\n", text);
    fflush(stdout);
    g_free(text);
    json_node_unref(root);
    g_object_unref(builder);
}

static JsonBuilder *event(const char *name)
{
    JsonBuilder *builder = json_builder_new();
    json_builder_begin_object(builder);
    json_builder_set_member_name(builder, "event");
    json_builder_add_string_value(builder, name);
    return builder;
}

static void member(JsonBuilder *builder, const char *name, const char *value)
{
    json_builder_set_member_name(builder, name);
    json_builder_add_string_value(builder, value ? value : "");
}

static void finish(JsonBuilder *builder)
{
    json_builder_end_object(builder);
    tell(builder);
}

static void error(const char *what)
{
    JsonBuilder *builder = event("error");
    member(builder, "text", what);
    finish(builder);
}

/* The event loop is GLib's. */
typedef struct {
    PurpleInputFunction function;
    gpointer data;
} Watch;

static gboolean input_ready(GIOChannel *source, GIOCondition condition, gpointer data)
{
    Watch *watch = data;
    int conditions = 0;
    if (condition & (G_IO_IN | G_IO_HUP | G_IO_ERR))
        conditions |= PURPLE_INPUT_READ;
    if (condition & (G_IO_OUT | G_IO_HUP | G_IO_ERR | G_IO_NVAL))
        conditions |= PURPLE_INPUT_WRITE;
    watch->function(watch->data, g_io_channel_unix_get_fd(source), conditions);
    return TRUE;
}

static guint input_add(gint fd, PurpleInputCondition condition, PurpleInputFunction function, gpointer data)
{
    Watch *watch = g_new0(Watch, 1);
    int conditions = 0;
    watch->function = function;
    watch->data = data;
    if (condition & PURPLE_INPUT_READ)
        conditions |= G_IO_IN | G_IO_HUP | G_IO_ERR;
    if (condition & PURPLE_INPUT_WRITE)
        conditions |= G_IO_OUT | G_IO_HUP | G_IO_ERR | G_IO_NVAL;
    GIOChannel *channel = g_io_channel_unix_new(fd);
    guint id = g_io_add_watch_full(channel, G_PRIORITY_DEFAULT, conditions, input_ready, watch, g_free);
    g_io_channel_unref(channel);
    return id;
}

static PurpleEventLoopUiOps loop_ops = {
    g_timeout_add, g_source_remove, input_add, g_source_remove, NULL, g_timeout_add_seconds,
    NULL, NULL, NULL,
};

/* libpurple asks questions, such as whether to trust an unknown certificate. Nobody is
 * there to answer, so the careful answer is given and the question passed on. */
static void *request_action(const char *title, const char *primary, const char *secondary, int default_action,
                            PurpleAccount *account, const char *who, PurpleConversation *conv, void *user_data,
                            size_t count, va_list actions)
{
    (void)default_action, (void)who, (void)conv;
    GCallback chosen = NULL;
    size_t careful = count;
    GCallback callbacks[16] = {0};
    for (size_t index = 0; index < count && index < G_N_ELEMENTS(callbacks); index++) {
        const char *label = va_arg(actions, const char *);
        callbacks[index] = va_arg(actions, GCallback);
        if (label && (g_strrstr(label, "Reject") || g_strrstr(label, "Cancel") || g_strrstr(label, "No") ||
                      g_strrstr(label, "Deny")))
            careful = index;
    }
    JsonBuilder *builder = event("question");
    member(builder, "user", account ? purple_account_get_username(account) : "");
    member(builder, "text", primary ? primary : title);
    member(builder, "detail", secondary);
    finish(builder);
    if (careful < count && careful < G_N_ELEMENTS(callbacks))
        chosen = callbacks[careful];
    if (chosen)
        ((PurpleRequestActionCb)chosen)(user_data, (int)careful);
    return NULL;
}

static PurpleRequestUiOps request_ops = {
    .request_action = request_action,
};

static void account_state(PurpleAccount *account, const char *state, const char *detail)
{
    JsonBuilder *builder = event("account");
    member(builder, "protocol", purple_account_get_protocol_id(account));
    member(builder, "user", purple_account_get_username(account));
    member(builder, "state", state);
    member(builder, "detail", detail);
    finish(builder);
}

static void signed_on(PurpleConnection *connection, gpointer data)
{
    (void)data;
    account_state(purple_connection_get_account(connection), "connected", NULL);
}

static void signed_off(PurpleConnection *connection, gpointer data)
{
    (void)data;
    account_state(purple_connection_get_account(connection), "disconnected", NULL);
}

static void connection_error(PurpleConnection *connection, PurpleConnectionError reason, const char *detail,
                             gpointer data)
{
    (void)reason, (void)data;
    account_state(purple_connection_get_account(connection), "failed", detail);
}

static void received(PurpleAccount *account, char *sender, char *message, PurpleConversation *conv,
                     PurpleMessageFlags flags, gpointer data)
{
    (void)conv, (void)data;
    if (flags & (PURPLE_MESSAGE_SEND | PURPLE_MESSAGE_SYSTEM))
        return;
    gchar *text = purple_markup_strip_html(message);
    gchar *who = g_strdup(purple_normalize(account, sender));
    JsonBuilder *builder = event("message");
    member(builder, "protocol", purple_account_get_protocol_id(account));
    member(builder, "user", purple_account_get_username(account));
    member(builder, "from", who);
    member(builder, "text", text);
    finish(builder);
    g_free(who);
    g_free(text);
}

static PurpleAccount *find(JsonObject *ask)
{
    const char *protocol = json_object_get_string_member_with_default(ask, "protocol", "");
    const char *user = json_object_get_string_member_with_default(ask, "user", "");
    return purple_accounts_find(user, protocol);
}

static void list_accounts(void)
{
    JsonBuilder *builder = event("accounts");
    json_builder_set_member_name(builder, "accounts");
    json_builder_begin_array(builder);
    for (GList *item = purple_accounts_get_all(); item; item = item->next) {
        PurpleAccount *account = item->data;
        json_builder_begin_object(builder);
        member(builder, "protocol", purple_account_get_protocol_id(account));
        member(builder, "user", purple_account_get_username(account));
        member(builder, "state", purple_account_is_connected(account) ? "connected" :
                                 purple_account_is_connecting(account) ? "connecting" : "disconnected");
        json_builder_end_object(builder);
    }
    json_builder_end_array(builder);
    finish(builder);
}

static void list_protocols(void)
{
    JsonBuilder *builder = event("protocols");
    json_builder_set_member_name(builder, "protocols");
    json_builder_begin_array(builder);
    for (GList *item = purple_plugins_get_protocols(); item; item = item->next) {
        PurplePlugin *plugin = item->data;
        json_builder_begin_object(builder);
        member(builder, "id", plugin->info->id);
        member(builder, "name", plugin->info->name);
        json_builder_end_object(builder);
    }
    json_builder_end_array(builder);
    finish(builder);
}

static void answer(JsonObject *ask)
{
    const char *what = json_object_get_string_member_with_default(ask, "ask", "");
    if (!strcmp(what, "protocols")) {
        list_protocols();
    } else if (!strcmp(what, "accounts")) {
        list_accounts();
    } else if (!strcmp(what, "add")) {
        const char *protocol = json_object_get_string_member_with_default(ask, "protocol", "");
        const char *user = json_object_get_string_member_with_default(ask, "user", "");
        if (!purple_find_prpl(protocol) || !*user) {
            error("There is no such kind of account");
            return;
        }
        PurpleAccount *account = find(ask);
        if (!account) {
            account = purple_account_new(user, protocol);
            purple_accounts_add(account);
        }
        /* Settings such as a server's port; each is a text, a number or a yes or no. */
        JsonObject *options = json_object_has_member(ask, "options") ?
            json_object_get_object_member(ask, "options") : NULL;
        GList *names = options ? json_object_get_members(options) : NULL;
        for (GList *name = names; name; name = name->next) {
            JsonNode *value = json_object_get_member(options, name->data);
            GType type = json_node_get_value_type(value);
            if (type == G_TYPE_BOOLEAN)
                purple_account_set_bool(account, name->data, json_node_get_boolean(value));
            else if (type == G_TYPE_INT64)
                purple_account_set_int(account, name->data, (int)json_node_get_int(value));
            else if (type == G_TYPE_STRING)
                purple_account_set_string(account, name->data, json_node_get_string(value));
        }
        g_list_free(names);
        purple_account_set_remember_password(account, TRUE);
        purple_account_set_password(account, json_object_get_string_member_with_default(ask, "password", ""));
        purple_account_set_enabled(account, UI, TRUE);
        purple_account_connect(account);
        list_accounts();
    } else if (!strcmp(what, "remove")) {
        PurpleAccount *account = find(ask);
        if (account)
            purple_accounts_delete(account);
        list_accounts();
    } else if (!strcmp(what, "send")) {
        PurpleAccount *account = find(ask);
        const char *to = json_object_get_string_member_with_default(ask, "to", "");
        const char *text = json_object_get_string_member_with_default(ask, "text", "");
        if (!account || !purple_account_is_connected(account) || !*to || !*text) {
            error("The account is not connected");
            return;
        }
        PurpleConversation *conv = purple_find_conversation_with_account(PURPLE_CONV_TYPE_IM, to, account);
        if (!conv)
            conv = purple_conversation_new(PURPLE_CONV_TYPE_IM, account, to);
        gchar *escaped = g_markup_escape_text(text, -1);
        purple_conv_im_send(PURPLE_CONV_IM(conv), escaped);
        g_free(escaped);
        JsonBuilder *builder = event("sent");
        member(builder, "protocol", purple_account_get_protocol_id(account));
        member(builder, "user", purple_account_get_username(account));
        member(builder, "to", to);
        finish(builder);
    } else {
        error("Unknown question");
    }
}

/* Every whole line that has come, not only the first: lines that arrive together
 * wait in the channel's buffer, and the descriptor would not wake us for them. */
static gboolean read_lines(GIOChannel *channel, GIOCondition condition, gpointer data)
{
    GMainLoop *loop = data;
    (void)condition;
    do {
        gchar *line = NULL;
        gsize length = 0;
        GIOStatus status = g_io_channel_read_line(channel, &line, &length, NULL, NULL);
        if (status == G_IO_STATUS_EOF || status == G_IO_STATUS_ERROR) {
            g_free(line);
            g_main_loop_quit(loop);
            return FALSE;
        }
        if (status != G_IO_STATUS_NORMAL)
            break;
        if (line && length < 64 * 1024) {
            JsonParser *parser = json_parser_new();
            if (json_parser_load_from_data(parser, line, -1, NULL) &&
                JSON_NODE_HOLDS_OBJECT(json_parser_get_root(parser)))
                answer(json_node_get_object(json_parser_get_root(parser)));
            else
                error("That was not a question");
            g_object_unref(parser);
        }
        g_free(line);
    } while (g_io_channel_get_buffer_condition(channel) & G_IO_IN);
    return TRUE;
}

int main(int argc, char **argv)
{
    if (argc != 2) {
        fprintf(stderr, "Usage: tarot-purple FOLDER\n");
        return 2;
    }
    GMainLoop *loop = g_main_loop_new(NULL, FALSE);
    purple_util_set_user_dir(argv[1]);
    purple_debug_set_enabled(FALSE);
    purple_eventloop_set_ui_ops(&loop_ops);
    purple_request_set_ui_ops(&request_ops);
    if (!purple_core_init(UI)) {
        fprintf(stderr, "libpurple could not start\n");
        return 1;
    }
    purple_set_blist(purple_blist_new());
    purple_blist_load();
    purple_prefs_load();
    /* Messages keeps the conversations; libpurple would keep a second, hidden copy. */
    purple_prefs_set_bool("/purple/logging/log_ims", FALSE);
    purple_prefs_set_bool("/purple/logging/log_chats", FALSE);
    purple_prefs_set_bool("/purple/logging/log_system", FALSE);
    void *connections = purple_connections_get_handle();
    purple_signal_connect(connections, "signed-on", &handle, PURPLE_CALLBACK(signed_on), NULL);
    purple_signal_connect(connections, "signed-off", &handle, PURPLE_CALLBACK(signed_off), NULL);
    purple_signal_connect(connections, "connection-error", &handle, PURPLE_CALLBACK(connection_error), NULL);
    purple_signal_connect(purple_conversations_get_handle(), "received-im-msg", &handle,
                          PURPLE_CALLBACK(received), NULL);
    purple_savedstatus_activate(purple_savedstatus_new(NULL, PURPLE_STATUS_AVAILABLE));
    GIOChannel *input = g_io_channel_unix_new(STDIN_FILENO);
    g_io_add_watch(input, G_IO_IN | G_IO_HUP | G_IO_ERR, read_lines, loop);
    list_accounts();
    g_main_loop_run(loop);
    purple_core_quit();
    return 0;
}

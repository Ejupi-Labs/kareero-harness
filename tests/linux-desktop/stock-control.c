/* Diagnostic control: no product source or data. */
#include <gtk/gtk.h>
#include <webkit2/webkit2.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static GtkWidget *window;
static WebKitWebView *view;
static int event_fd = -1;
static void marker(const char *s) { if (event_fd >= 0) (void)write(event_fd, s, strlen(s)); }

/* Preserve GLib's default writer and fatal flags; only a positively bound
   fixed source site is mirrored as a nonsecret event. */
static GLogWriterOutput writer(GLogLevelFlags level, const GLogField *fields,
                              gsize count, gpointer unused) {
  const char *file = NULL, *message = NULL;
  (void)unused;
  if (!(level & G_LOG_LEVEL_ERROR)) return g_log_writer_default(level, fields, count, NULL);
  for (gsize i = 0; i < count; i++) {
    if (!fields[i].value || fields[i].length != -1) continue;
    if (!strcmp(fields[i].key, "CODE_FILE")) file = fields[i].value;
    if (!strcmp(fields[i].key, "MESSAGE")) message = fields[i].value;
  }
  if (file && message && (g_str_has_suffix(file, "/ProcessLauncherGLib.cpp") || !strcmp(file, "ProcessLauncherGLib.cpp")) &&
      !strcmp(message, "Failed to read pid from child process"))
    marker("SITE=WEBKIT_PROCESS_LAUNCHER_PID_READ\n");
  if (file && message && (g_str_has_suffix(file, "/XDGDBusProxy.cpp") || !strcmp(file, "XDGDBusProxy.cpp"))) {
    if (g_str_has_prefix(message, "Failed to fully launch dbus-proxy: ")) marker("SITE=WEBKIT_DBUS_PROXY_LAUNCH\n");
    else if (g_str_has_prefix(message, "Failed to make syncfds for dbus-proxy: ")) marker("SITE=WEBKIT_DBUS_PROXY_SYNC\n");
    else if (g_str_has_prefix(message, "Failed to start dbus proxy: ")) marker("SITE=WEBKIT_DBUS_PROXY_START\n");
  }
  return g_log_writer_default(level, fields, count, NULL);
}

static gboolean ready(gpointer unused) {
  (void)unused;
  GdkWindow *native = gtk_widget_get_window(window);
  if (native && gdk_window_is_viewable(native) && gtk_widget_get_mapped(GTK_WIDGET(view)) &&
      gtk_widget_get_scale_factor(GTK_WIDGET(view)) == 1 &&
      !g_strcmp0(webkit_web_view_get_title(view), "Kareero WebKit display control"))
    marker("CONTROL_RENDER_READY\n");
  else
    marker("CONTROL_RENDER_UNAVAILABLE\n");
  return G_SOURCE_REMOVE;
}

static void load_changed(WebKitWebView *webview, WebKitLoadEvent event, gpointer unused) {
  (void)webview; (void)unused;
  if (event == WEBKIT_LOAD_FINISHED) {
    marker("CONTROL_LOAD_FINISHED\n");
    g_timeout_add(300, ready, NULL);
  }
}

int main(int argc, char **argv) {
  const char *fd_text = getenv("KAREERO_DESKTOP_EVENT_FD");
  char *end = NULL;
  long parsed = fd_text ? strtol(fd_text, &end, 10) : -1;
  if (!fd_text || !end || *end || parsed < 3 || parsed > 1048576) return 4;
  event_fd = (int)parsed;
  if (fcntl(event_fd, F_SETFD, FD_CLOEXEC) < 0) return 4;
  unsetenv("KAREERO_DESKTOP_EVENT_FD");
  g_log_set_writer_func(writer, NULL, NULL);
  if (!gtk_init_check(&argc, &argv)) { marker("CONTROL_GTK_UNAVAILABLE\n"); return 2; }
  WebKitWebContext *context = webkit_web_context_new();
  webkit_web_context_set_sandbox_enabled(context, TRUE);
  if (!webkit_web_context_get_sandbox_enabled(context)) { marker("CONTROL_SANDBOX_UNAVAILABLE\n"); return 3; }
  marker("CONTROL_SANDBOX_ENABLED\n");
  window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
  gtk_window_set_title(GTK_WINDOW(window), "Kareero WebKit display control");
  gtk_window_set_default_size(GTK_WINDOW(window), 640, 480);
  view = WEBKIT_WEB_VIEW(webkit_web_view_new_with_context(context));
  g_signal_connect(window, "destroy", G_CALLBACK(gtk_main_quit), NULL);
  g_signal_connect(view, "load-changed", G_CALLBACK(load_changed), NULL);
  gtk_container_add(GTK_CONTAINER(window), GTK_WIDGET(view));
  gtk_widget_show_all(window);
  webkit_web_view_load_html(view, "<!doctype html><html><head><title>Kareero WebKit display control</title></head><body style='margin:0;background:#f5f5f5'><div style='position:absolute;left:40px;top:40px;width:180px;height:120px;background:rgb(17,43,91)'></div><p style='position:absolute;left:240px;top:40px;color:#111'>Kareero WebKit display control</p></body></html>", NULL);
  gtk_main();
  g_object_unref(context);
  return 0;
}

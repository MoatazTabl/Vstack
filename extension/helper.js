// Separate process: GJS can't offer several clipboard formats from inside the shell.
// Goes through Xwayland, where an app may own the clipboard without having focus.
// Reads one JSON line per copy, {mime: base64}. Ends when the shell closes the pipe.
import Gdk from 'gi://Gdk?version=4.0';
import Gio from 'gi://Gio';
import GioUnix from 'gi://GioUnix';
import GLib from 'gi://GLib';
import Gtk from 'gi://Gtk?version=4.0';

Gio._promisify(Gio.DataInputStream.prototype, 'read_line_async');
Gtk.init();
const clipboard = Gdk.Display.get_default().get_clipboard();
const input = new Gio.DataInputStream({base_stream: new GioUnix.InputStream({fd: 0})});
const loop = new GLib.MainLoop(null, false);

(async () => {
    for (;;) {
        const [line] = await input.read_line_async(GLib.PRIORITY_DEFAULT, null);
        if (line === null)
            break;
        const formats = Object.entries(JSON.parse(new TextDecoder().decode(line)));
        clipboard.set_content(Gdk.ContentProvider.new_union(formats.map(([mime, data]) =>
            Gdk.ContentProvider.new_for_bytes(mime, new GLib.Bytes(GLib.base64_decode(data))))));
    }
})().catch(error => printerr(`Vstack helper: ${error.message}`)).finally(() => loop.quit());
loop.run();

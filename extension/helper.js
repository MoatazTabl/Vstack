// Separate process: GJS can't offer several clipboard formats from inside the shell, or notice reads.
// Goes through Xwayland, where an app may own the clipboard without having focus.
// Reads one JSON line per copy, {number, formats: {mime: base64}}. Ends when the shell closes the pipe.
// If a copy has a number, it is written back as a line each time an app reads that copy.
import Gdk from 'gi://Gdk?version=4.0';
import Gio from 'gi://Gio';
import GioUnix from 'gi://GioUnix';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Gtk from 'gi://Gtk?version=4.0';

Gio._promisify(Gio.DataInputStream.prototype, 'read_line_async');
Gtk.init();
const clipboard = Gdk.Display.get_default().get_clipboard();
const input = new Gio.DataInputStream({base_stream: new GioUnix.InputStream({fd: 0})});
const loop = new GLib.MainLoop(null, false);

// GTK asks a serializer for the contents at every read. It finds them by type, so each format has its own.
const watched = new Map(['text/plain;charset=utf-8', 'text/html', 'text/rtf'].map((mime, index) => {
    const type = GObject.registerClass({GTypeName: `VstackWatched${index}`}, class extends GObject.Object {});
    Gdk.content_register_serializer(type.$gtype, mime, serializer => {
        const {number, bytes} = serializer.get_value();
        print(number);
        serializer.get_output_stream().splice_async(Gio.MemoryInputStream.new_from_bytes(bytes),
            Gio.OutputStreamSpliceFlags.NONE, serializer.get_priority(), serializer.get_cancellable(), (stream, result) => {
                try {
                    stream.splice_finish(result);
                    serializer.return_success();
                } catch (error) {
                    serializer.return_error(error);
                }
            });
    });
    return [mime, type];
}));

function provider(mime, bytes, number) {
    const type = number && watched.get(mime);
    return type ? Gdk.ContentProvider.new_for_value(Object.assign(new type(), {number, bytes}))
        : Gdk.ContentProvider.new_for_bytes(mime, bytes);
}

(async () => {
    for (;;) {
        const [line] = await input.read_line_async(GLib.PRIORITY_DEFAULT, null);
        if (line === null)
            break;
        const {number, formats} = JSON.parse(new TextDecoder().decode(line));
        clipboard.set_content(Gdk.ContentProvider.new_union(Object.entries(formats).map(([mime, data]) =>
            provider(mime, new GLib.Bytes(GLib.base64_decode(data)), number))));
    }
})().catch(error => printerr(`Vstack helper: ${error.message}`)).finally(() => loop.quit());
loop.run();

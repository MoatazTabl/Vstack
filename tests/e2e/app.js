// A small real app to copy from and paste into. F5 copies formatted text, F7 HTML only,
// F8 text over the limit. After each paste it writes what the clipboard offered to app.json.
import Gdk from 'gi://Gdk?version=4.0';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Gtk from 'gi://Gtk?version=4.0';

Gio._promisify(Gio.OutputStream.prototype, 'splice_async');
Gio._promisify(Gdk.Clipboard.prototype, 'read_async');
const out = GLib.getenv('E2E_OUT');
const provider = formats => Gdk.ContentProvider.new_union(Object.entries(formats).map(([mime, text]) =>
    Gdk.ContentProvider.new_for_bytes(mime, new GLib.Bytes(new TextEncoder().encode(text)))));
const TEXT = 'text/plain;charset=utf-8';
const COPIES = {
    [Gdk.KEY_F5]: {[TEXT]: '\tif (x)\r\n\t  مرحبا 🎉  \n', 'text/html': '<b>\tمرحبا</b>\n ', 'text/rtf': '{\\rtf1 hi}'},
    [Gdk.KEY_F7]: {'text/html': '<p>only &amp; html</p>'},
    [Gdk.KEY_F8]: {[TEXT]: 'x'.repeat(100 * 1024 + 1)},
};

const app = new Gtk.Application({application_id: GLib.getenv('E2E_APP') ?? 'io.github.vstack.TestApp'});
app.connect('activate', () => {
    const view = new Gtk.TextView();
    const window = new Gtk.ApplicationWindow({application: app, child: view, default_width: 400, default_height: 300});
    const keys = new Gtk.EventControllerKey({propagation_phase: Gtk.PropagationPhase.CAPTURE});
    keys.connect('key-pressed', (_keys, value) => {
        if (!COPIES[value])
            return false;
        view.get_clipboard().set_content(provider(COPIES[value]));
        return true;
    });
    view.add_controller(keys);
    const report = async () => {
        const pasted = new Promise(resolve => {
            const id = view.buffer.connect('paste-done', () => {
                view.buffer.disconnect(id);
                resolve();
            });
        });
        const clipboard = view.get_clipboard();
        const got = {};
        for (const mime of [TEXT, 'text/html', 'text/rtf']) {
            try {
                const [stream] = await clipboard.read_async([mime], 0, null);
                const sink = Gio.MemoryOutputStream.new_resizable();
                await sink.splice_async(stream, Gio.OutputStreamSpliceFlags.CLOSE_SOURCE | Gio.OutputStreamSpliceFlags.CLOSE_TARGET, 0, null);
                got[mime] = new TextDecoder().decode(sink.steal_as_bytes().toArray());
            } catch {}
        }
        await pasted;
        got.view = view.buffer.text;
        GLib.file_set_contents(`${out}/app.json`, JSON.stringify(got));
    };
    view.connect('paste-clipboard', () => {
        report();
    });
    window.present();
});
app.run([]);

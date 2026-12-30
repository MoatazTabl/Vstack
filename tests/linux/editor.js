// A small app to copy from and paste into: `editor.js file [id of the app]`. It saves every change at once.
// Of files that are dropped on it, it writes how many there were.
import Gdk from 'gi://Gdk?version=4.0';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Gtk from 'gi://Gtk?version=4.0';

const [path, id = 'io.github.MoatazTabl.Vstack.Editor'] = ARGV;
const app = new Gtk.Application({application_id: id, flags: Gio.ApplicationFlags.NON_UNIQUE});
app.connect('activate', () => {
    const view = new Gtk.TextView({top_margin: 8, left_margin: 8, monospace: true});
    view.buffer.text = new TextDecoder().decode(GLib.file_get_contents(path)[1]);
    view.buffer.place_cursor(view.buffer.get_end_iter());
    view.buffer.connect('changed', () => GLib.file_set_contents(path, view.buffer.text));
    const drop = Gtk.DropTarget.new(Gdk.FileList.$gtype, Gdk.DragAction.COPY);
    drop.connect('drop', (_, list) => {
        view.buffer.insert(view.buffer.get_end_iter(), `files:${list.get_files().length}`, -1);
        return true;
    });
    view.add_controller(drop);
    const window = new Gtk.ApplicationWindow({application: app, child: view, title: 'Editor'});
    window.maximize();
    window.present();
});
app.run([]);

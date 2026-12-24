import Adw from 'gi://Adw';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

const APP_ID = 'io.github.MoatazTabl.Vstack';
const NAME = [`${APP_ID}1`, 'HideSecrets'];

Gio._promisify(Gio.DBusConnection.prototype, 'call');

const call = (method, types, ...args) => Gio.DBus.session.call(APP_ID, '/io/github/MoatazTabl/Vstack',
    'org.freedesktop.DBus.Properties', method, new GLib.Variant(types, args), null, Gio.DBusCallFlags.NONE, -1, null);

/** The daemon keeps these settings, so they also count for the KDE version. */
export default class VstackPreferences extends ExtensionPreferences {
    async fillPreferencesWindow(window) {
        const row = new Adw.SwitchRow({
            title: 'Hide passwords and keys',
            subtitle: 'And delete them after a minute, unless they are pinned',
            sensitive: false,
        });
        const group = new Adw.PreferencesGroup();
        const page = new Adw.PreferencesPage();
        group.add(row);
        page.add(group);
        window.add(page);

        const fail = error => {
            console.warn(`Vstack: ${error.message}`);
            window.add_toast(new Adw.Toast({title: 'The history service can\'t be reached'}));
        };
        try {
            [row.active] = (await call('Get', '(ss)', ...NAME)).recursiveUnpack();
            row.sensitive = true;
        } catch (error) {
            fail(error);
        }
        row.connect('notify::active', () =>
            call('Set', '(ssv)', ...NAME, GLib.Variant.new_boolean(row.active)).catch(fail));
    }
}

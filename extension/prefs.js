import Adw from 'gi://Adw';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

const APP_ID = 'io.github.MoatazTabl.Vstack';
const INTERFACE = `${APP_ID}1`;

Gio._promisify(Gio.DBusConnection.prototype, 'call');

const call = (method, types, ...args) => Gio.DBus.session.call(APP_ID, '/io/github/MoatazTabl/Vstack',
    'org.freedesktop.DBus.Properties', method, new GLib.Variant(types, args), null, Gio.DBusCallFlags.NONE, -1, null);

/** The daemon keeps these settings, so they also count for the KDE version. */
export default class VstackPreferences extends ExtensionPreferences {
    async fillPreferencesWindow(window) {
        const group = new Adw.PreferencesGroup();
        const page = new Adw.PreferencesPage();
        page.add(group);
        window.add(page);

        const fail = error => {
            console.warn(`Vstack: ${error.message}`);
            window.add_toast(new Adw.Toast({title: 'The history service can\'t be reached'}));
        };
        const addSwitch = async (name, title, subtitle) => {
            const row = new Adw.SwitchRow({title, subtitle, sensitive: false});
            group.add(row);
            try {
                [row.active] = (await call('Get', '(ss)', INTERFACE, name)).recursiveUnpack();
                row.sensitive = true;
            } catch (error) {
                fail(error);
            }
            row.connect('notify::active', () =>
                call('Set', '(ssv)', INTERFACE, name, GLib.Variant.new_boolean(row.active)).catch(fail));
        };
        await addSwitch('HideSecrets', 'Hide passwords and keys', 'What is certainly one is deleted after a minute');
        await addSwitch('HideCodes', 'Hide one-time codes', 'Copies of only 6 to 8 digits. They are deleted after five minutes');
    }
}

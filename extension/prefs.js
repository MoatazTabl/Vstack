import Adw from 'gi://Adw';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Gtk from 'gi://Gtk?version=4.0';

import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

import {readOwnPacks} from './ownPacks.js';
import {packs} from './packs.js';

const APP_ID = 'io.github.MoatazTabl.Vstack';
const INTERFACE = `${APP_ID}1`;

Gio._promisify(Gio.DBusConnection.prototype, 'call');

const call = (method, types, ...args) => Gio.DBus.session.call(APP_ID, '/io/github/MoatazTabl/Vstack',
    'org.freedesktop.DBus.Properties', method, new GLib.Variant(types, args), null, Gio.DBusCallFlags.NONE, -1, null);

export default class VstackPreferences extends ExtensionPreferences {
    async fillPreferencesWindow(window) {
        // The daemon keeps these settings, so they also count for the KDE version.
        const group = new Adw.PreferencesGroup();
        const page = new Adw.PreferencesPage({title: 'Privacy', icon_name: 'security-high-symbolic'});
        page.add(group);
        window.add(await this._themes());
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
    async _themes() {
        const settings = this.getSettings();
        const page = new Adw.PreferencesPage({title: 'Themes', icon_name: 'applications-graphics-symbolic'});

        const modes = ['system', 'light', 'dark'];
        const mode = new Adw.ComboRow({
            title: 'Light or dark',
            model: Gtk.StringList.new(['Like the system', 'Light', 'Dark']),
            selected: modes.indexOf(settings.get_string('theme')),
        });
        mode.connect('notify::selected', () => settings.set_string('theme', modes[mode.selected]));
        const first = new Adw.PreferencesGroup();
        first.add(mode);
        page.add(first);

        const group = new Adw.PreferencesGroup({title: 'Colours'});
        page.add(group);
        const own = await readOwnPacks();
        const chosen = settings.get_string('pack');
        let leader = null;
        for (const {id, name, dark} of [{id: 'vstack', name: 'Vstack'}, ...packs, ...own]) {
            const check = new Gtk.CheckButton({valign: Gtk.Align.CENTER, active: id === chosen, group: leader});
            leader ??= check;
            check.connect('toggled', () => {
                if (check.active)
                    settings.set_string('pack', id);
            });
            const row = new Adw.ActionRow({title: GLib.markup_escape_text(name, -1), activatable_widget: check});
            row.add_prefix(check);
            const {code, link, image, file} = dark ?? {code: '#ffc247', link: '#93a5ee', image: '#4a5ca8', file: '#f2f2f2'};
            const dots = [code, link, image, file].map(color => `<span foreground="${color}">●</span>`).join(' ');
            row.add_suffix(new Gtk.Label({label: dots, use_markup: true}));
            group.add(row);
        }
        return page;
    }
}

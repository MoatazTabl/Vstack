// The shortcuts that GNOME has already.
import Gio from 'gi://Gio';

const SCHEMAS = {
    'org.gnome.desktop.wm.keybindings': 'Windows',
    'org.gnome.shell.keybindings': 'GNOME',
    'org.gnome.mutter.keybindings': 'Windows',
    'org.gnome.mutter.wayland.keybindings': 'GNOME',
    'org.gnome.settings-daemon.plugins.media-keys': 'GNOME',
};
const MEDIA = 'org.gnome.settings-daemon.plugins.media-keys';
const CUSTOM = `${MEDIA}.custom-keybinding`;
const NAMES = {mod4: 'super', meta: 'super', ctrl: 'control', primary: 'control', mod1: 'alt'};

/** The same for all ways to write a shortcut, or null if it isn't one. */
export function normalize(keys) {
    const match = /^((?:<[^<>]+>)*)([^<>]+)$/.exec(keys);
    if (!match)
        return null;
    const held = [...match[1].matchAll(/<([^<>]+)>/g)].map(([, name]) => NAMES[name.toLowerCase()] ?? name.toLowerCase());
    let key = match[2].toLowerCase();
    // Signs have a name, or a number.
    if (/^u[0-9a-f]{4}$/.test(key))
        key = String.fromCodePoint(parseInt(key.slice(1), 16));
    key = {space: ' ', comma: ',', period: '.', minus: '-', equal: '=', slash: '/', semicolon: ';', apostrophe: '\'',
        grave: '`', bracketleft: '[', bracketright: ']', backslash: '\\', above_tab: '`'}[key] ?? key;
    return [...new Set(held)].sort().concat(key).join('+');
}

/** What else these keys do: the app, the action, and where that is saved. Null if they are no shortcut. */
export function findUsers(keys) {
    const wanted = normalize(keys);
    if (!wanted)
        return null;
    const users = [];
    const source = Gio.SettingsSchemaSource.get_default();
    const look = (settings, key, app, action) => {
        const value = settings.get_value(key);
        const type = value.get_type_string();
        if (type !== 'as' && type !== 's')
            return;
        const known = type === 'as' ? value.deepUnpack() : [value.deepUnpack()];
        if (known.some(one => normalize(one) === wanted))
            users.push({app, action, settings, key, isList: type === 'as'});
    };
    for (const [id, app] of Object.entries(SCHEMAS)) {
        const schema = source.lookup(id, true);
        if (!schema)
            continue;
        const settings = new Gio.Settings({settings_schema: schema});
        for (const key of schema.list_keys())
            look(settings, key, app, schema.get_key(key).get_summary() ?? key);
        if (id !== MEDIA || !schema.has_key('custom-keybindings'))
            continue;
        for (const path of settings.get_strv('custom-keybindings')) {
            const custom = new Gio.Settings({schema_id: CUSTOM, path});
            look(custom, 'binding', 'Own shortcuts', custom.get_string('name'));
        }
    }
    return users;
}

/** Take these keys away from everything else, which keeps its others. */
export function release(users, keys) {
    const wanted = normalize(keys);
    for (const {settings, key, isList} of users) {
        if (isList)
            settings.set_strv(key, settings.get_strv(key).filter(one => normalize(one) !== wanted));
        else
            settings.set_string(key, '');
    }
}

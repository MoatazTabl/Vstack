// The packs of colours that the user made: every themes/*.json beside the settings of the other versions.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {fromFile} from './packs.js';

Gio._promisify(Gio.File.prototype, 'enumerate_children_async');
Gio._promisify(Gio.File.prototype, 'load_contents_async');
Gio._promisify(Gio.FileEnumerator.prototype, 'next_files_async');

const MOST = 50;
const MOST_BYTES = 100000;

export async function readOwnPacks(cancellable = null) {
    const folder = Gio.File.new_for_path(GLib.build_filenamev([GLib.get_user_config_dir(), 'vstack', 'themes']));
    let files;
    try {
        const all = await folder.enumerate_children_async('standard::name,standard::type,standard::size',
            Gio.FileQueryInfoFlags.NONE, GLib.PRIORITY_DEFAULT, cancellable);
        files = await all.next_files_async(1000, GLib.PRIORITY_DEFAULT, cancellable);
    } catch {
        return [];  // there is no such folder
    }
    const names = files.filter(file => file.get_file_type() === Gio.FileType.REGULAR && file.get_size() < MOST_BYTES)
        .map(file => file.get_name()).filter(name => name.endsWith('.json')).sort().slice(0, MOST);
    const packs = await Promise.all(names.map(async name => {
        try {
            const [bytes] = await folder.get_child(name).load_contents_async(cancellable);
            return fromFile(`own:${name.slice(0, -5)}`, JSON.parse(new TextDecoder().decode(bytes)));
        } catch (error) {
            console.warn(`Vstack: the theme ${name} can't be read: ${error.message}`);
            return null;
        }
    }));
    return packs.filter(pack => pack);
}

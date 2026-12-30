// The part of Vstack that has to run inside GNOME Shell. The program vstack-gnome shows everything and has the history.
// It uses this over D-Bus, see crates/gnome/src/shell.rs.
import Gio from 'gi://Gio';
import GioUnix from 'gi://GioUnix';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {Clipboard} from './clipboard.js';
import {Icon} from './icon.js';
import {Recorder} from './recorder.js';
import {findUsers, release} from './shortcuts.js';
import {Windows} from './windows.js';

const PROGRAM = 'io.github.MoatazTabl.Vstack.Toolbelt';
const NAME = 'io.github.MoatazTabl.Vstack.Shell';
const PATH = '/io/github/MoatazTabl/Vstack/Shell';
const INTERFACE = `
<node>
  <interface name="${NAME}1">
    <method name="Attach"><arg type="i" direction="in"/><arg type="b" direction="out"/><arg type="b" direction="out"/></method>
    <method name="Detach"/>
    <method name="ShowPause"><arg type="i" direction="in"/></method>
    <method name="Read"><arg type="u" direction="in"/><arg type="s" direction="in"/><arg type="h" direction="in"/></method>
    <method name="OfferText"><arg type="s" direction="in"/></method>
    <method name="Pointer"><arg type="s" direction="out"/><arg type="d" direction="out"/><arg type="d" direction="out"/></method>
    <method name="Covered"><arg type="b" direction="out"/></method>
    <method name="ShowWords"><arg type="a{ss}" direction="in"/></method>
    <method name="CanBlur"><arg type="b" direction="out"/></method>
    <method name="Blur"><arg type="s" direction="in"/><arg type="a(iiiiii)" direction="in"/></method>
    <method name="WatchShelf"><arg type="b" direction="in"/></method>
    <method name="Restore"/>
    <method name="Paste"><arg type="b" direction="out"/></method>
    <method name="WatchPaste"><arg type="t" direction="in"/></method>
    <method name="Running"><arg type="as" direction="out"/></method>
    <method name="Token"><arg type="s" direction="out"/></method>
    <method name="Record"><arg type="u" direction="out"/><arg type="u" direction="out"/><arg type="u" direction="out"/></method>
    <method name="StopRecording"/>
    <method name="Shortcut"><arg type="s" direction="out"/></method>
    <method name="SetShortcut"><arg type="s" direction="in"/><arg type="b" direction="in"/><arg type="s" direction="out"/><arg type="a(ss)" direction="out"/></method>
    <signal name="Pressed"><arg type="s"/><arg type="d"/><arg type="d"/></signal>
    <signal name="Copied"><arg type="u"/><arg type="as"/><arg type="s"/><arg type="as"/></signal>
    <signal name="Offered"/>
    <signal name="OrderedPaste"><arg type="t"/><arg type="b"/><arg type="x"/></signal>
    <signal name="Picked"><arg type="s"/><arg type="s"/></signal>
    <signal name="Looks"><arg type="b"/><arg type="b"/></signal>
  </interface>
</node>`;

const REFUSED = `${NAME}.Error`;

export default class VstackExtension extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._object = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._object.export(Gio.DBus.session, PATH);
        this._owned = Gio.bus_own_name_on_connection(Gio.DBus.session, NAME, Gio.BusNameOwnerFlags.NONE, null, null);
        this._cancellable = new Gio.Cancellable();
        // It also starts at login by itself. This is for whoever turns on the extension later.
        Gio.DBus.session.call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
            'StartServiceByName', new GLib.Variant('(su)', [PROGRAM, 0]), null, Gio.DBusCallFlags.NONE, -1, null)
            .catch(() => {});
    }

    disable() {
        this._cancellable.cancel();
        this._detach();
        this._object.unexport();
        Gio.bus_unown_name(this._owned);
        this._object = this._settings = this._cancellable = null;
    }

    // From the program

    async AttachAsync([pause], invocation) {
        const program = invocation.get_sender();
        try {
            await this._attach(program);
        } catch (error) {
            this._refuse(invocation, error);
            return;
        }
        this._icon.showPause(pause);
        const {enable_animations: animated, color_scheme: colors} = St.Settings.get();
        invocation.return_value(new GLib.Variant('(bb)', [!animated, colors !== St.SystemColorScheme.PREFER_DARK]));
    }

    async _attach(program) {
        const ask = async (method, name, type) => (await Gio.DBus.session.call('org.freedesktop.DBus', '/org/freedesktop/DBus',
            'org.freedesktop.DBus', method, new GLib.Variant('(s)', [name]), new GLib.VariantType(type),
            Gio.DBusCallFlags.NONE, -1, this._cancellable)).recursiveUnpack()[0];
        if (await ask('GetNameOwner', PROGRAM, '(s)') !== program)
            throw new Error('Only Vstack may use this');
        const pid = await ask('GetConnectionUnixProcessID', program, '(u)');
        this._detach();
        this._program = program;
        this._watch = Gio.bus_watch_name_on_connection(Gio.DBus.session, program, Gio.BusNameWatcherFlags.NONE,
            null, () => this._detach());
        this._windows = new Windows(pid);
        this._clipboard = new Clipboard(this._windows, (...copy) => this._tell('Copied', '(uassas)', ...copy), () => this._tell('Offered'));
        this._icon = new Icon((what, token) => {
            if (what === 'open')
                this._press();
            else
                this._tell('Picked', '(ss)', what, token);
        });
        const looks = St.Settings.get();
        looks.connectObject('notify::enable-animations', () => this._tellLooks(),
            'notify::color-scheme', () => this._tellLooks(), this);
        this._takeShortcuts();
        Main.wm.addKeybinding('toggle-popup', this._settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW, () => this._press());
    }

    _detach() {
        if (!this._program)
            return;
        this._program = null;
        this._watchShelf(false);
        Gio.bus_unwatch_name(this._watch);
        Main.wm.removeKeybinding('toggle-popup');
        this._giveShortcutsBack();
        St.Settings.get().disconnectObject(this);
        this._recorder?.stop();
        this._windows.destroy();
        this._clipboard.destroy();
        this._icon.destroy();
        this._windows = this._clipboard = this._icon = null;
    }

    DetachAsync(_values, invocation) {
        if (this._allows(invocation)) {
            this._detach();
            invocation.return_value(null);
        }
    }

    ShowPauseAsync([pause], invocation) {
        if (this._allows(invocation)) {
            this._icon.showPause(pause);
            invocation.return_value(null);
        }
    }

    ReadAsync([number, mime, index], invocation) {
        if (!this._allows(invocation))
            return;
        // Taken out of the message, which would keep the pipe open until JavaScript cleans up.
        const to = GioUnix.OutputStream.new(invocation.get_message().get_unix_fd_list().steal_fds()[index], true);
        this._clipboard.read(number, mime, to);
        invocation.return_value(null);
    }

    OfferTextAsync([text], invocation) {
        if (this._allows(invocation)) {
            this._clipboard.offerText(text);
            invocation.return_value(null);
        }
    }

    PointerAsync(_values, invocation) {
        if (this._allows(invocation))
            invocation.return_value(new GLib.Variant('(sdd)', this._windows.pointer()));
    }

    CoveredAsync(_values, invocation) {
        if (this._allows(invocation)) {
            const covered = global.display.get_monitor_in_fullscreen(global.display.get_current_monitor());
            invocation.return_value(new GLib.Variant('(b)', [covered]));
        }
    }

    ShowWordsAsync([words], invocation) {
        if (this._allows(invocation)) {
            this._icon.showWords(words);
            invocation.return_value(null);
        }
    }

    CanBlurAsync(_values, invocation) {
        if (this._allows(invocation))
            invocation.return_value(new GLib.Variant('(b)', [true]));
    }

    BlurAsync([title, areas], invocation) {
        if (!this._allows(invocation))
            return;
        try {
            this._windows.blur(title, areas);
            invocation.return_value(null);
        } catch (error) {
            this._refuse(invocation, error);
        }
    }

    WatchShelfAsync([keys], invocation) {
        if (this._allows(invocation)) {
            this._watchShelf(keys);
            invocation.return_value(null);
        }
    }

    RestoreAsync(_values, invocation) {
        if (this._allows(invocation)) {
            this._windows.restore();
            invocation.return_value(null);
        }
    }

    async PasteAsync(_values, invocation) {
        if (!this._allows(invocation))
            return;
        const window = await this._windows.restored();
        const pasted = window !== null && await this._clipboard.paste(window);
        invocation.return_value(new GLib.Variant('(b)', [pasted]));
    }

    WatchPasteAsync([number], invocation) {
        if (!this._allows(invocation))
            return;
        try {
            this._clipboard.watchPaste(number, pasted =>
                this._tell('OrderedPaste', '(tbx)', number, pasted, GLib.get_monotonic_time()));
            invocation.return_value(null);
        } catch (error) {
            this._refuse(invocation, error);
        }
    }

    RunningAsync(_values, invocation) {
        if (this._allows(invocation))
            invocation.return_value(new GLib.Variant('(as)', [this._windows.running()]));
    }

    TokenAsync(_values, invocation) {
        if (this._allows(invocation))
            invocation.return_value(new GLib.Variant('(s)', [Icon.token()]));
    }

    async RecordAsync(_values, invocation) {
        if (!this._allows(invocation))
            return;
        this._recorder?.stop();
        this._recorder = new Recorder();
        const keys = await this._recorder.keys;
        invocation.return_value(new GLib.Variant('(uuu)', keys));
    }

    StopRecordingAsync(_values, invocation) {
        if (this._allows(invocation)) {
            this._recorder?.stop();
            invocation.return_value(null);
        }
    }

    ShortcutAsync(_values, invocation) {
        if (this._allows(invocation))
            invocation.return_value(new GLib.Variant('(s)', [this._settings.get_strv('toggle-popup')[0] ?? '']));
    }

    SetShortcutAsync([keys, force], invocation) {
        if (!this._allows(invocation))
            return;
        const answer = (state, users = []) => invocation.return_value(new GLib.Variant('(sa(ss))', [state, users]));
        const users = findUsers(keys);
        if (!users) {
            answer('failed');
        } else if (users.length && !force) {
            answer('taken', users.map(({app, action}) => [app, action]));
        } else {
            this._giveShortcutsBack();
            release(users, keys);
            this._settings.set_strv('toggle-popup', [keys]);
            this._takeShortcuts();
            answer('changed');
        }
    }

    _allows(invocation) {
        if (invocation.get_sender() === this._program)
            return true;
        this._refuse(invocation, new Error('Attach first'));
        return false;
    }

    _refuse(invocation, error) {
        invocation.return_dbus_error(REFUSED, error.message);
    }

    // The shelf's shortcut.

    _watchShelf(keys) {
        if (this._shelfKeys)
            Main.wm.removeKeybinding('toggle-shelf');
        this._shelfKeys = keys;
        if (keys) {
            Main.wm.addKeybinding('toggle-shelf', this._settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
                Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW, () => this._tell('Picked', '(ss)', 'shelf', ''));
        }
    }

    // To the program

    _tell(signal, type = '()', ...values) {
        Gio.DBus.session.emit_signal(this._program, PATH, `${NAME}1`, signal, new GLib.Variant(type, values));
    }

    _tellLooks() {
        const {enable_animations: animated, color_scheme: colors} = St.Settings.get();
        this._tell('Looks', '(bb)', !animated, colors !== St.SystemColorScheme.PREFER_DARK);
    }

    _press() {
        Main.overview.hide();  // it covers all windows
        this._tell('Pressed', '(sdd)', ...this._windows.pointer());
    }

    // GNOME's message list opens with Super+V too. It keeps its other shortcut, Super+M.

    _takeShortcuts() {
        const shell = new Gio.Settings({schema_id: 'org.gnome.shell.keybindings'});
        const ours = this._settings.get_strv('toggle-popup').map(key => key.toLowerCase());
        const theirs = shell.get_strv('toggle-message-tray');
        const taken = theirs.filter(key => ours.includes(key.toLowerCase()));
        if (!taken.length)
            return;
        this._settings.set_strv('taken-shortcuts', taken);
        shell.set_strv('toggle-message-tray', theirs.filter(key => !taken.includes(key)));
    }

    _giveShortcutsBack() {
        const taken = this._settings.get_strv('taken-shortcuts');
        if (!taken.length)
            return;
        const shell = new Gio.Settings({schema_id: 'org.gnome.shell.keybindings'});
        const theirs = shell.get_strv('toggle-message-tray');
        shell.set_strv('toggle-message-tray', [...taken.filter(key => !theirs.includes(key)), ...theirs]);
        this._settings.reset('taken-shortcuts');
    }
}

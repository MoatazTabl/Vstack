import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {HIDDEN} from './history.js';
import {placePopup} from './position.js';

const WIDTH = 360;
const MAX_HEIGHT = 420;
const POINTER_GAP = 12;
const MOVED = 24;  // how far the pointer may go before the hotkey moves the popup instead of closing it
const POOL_SIZE = 10;
const PREVIEW_CHARS = 400;
const PREVIEW_LINES = 3;
// Of each recent item. The daemon searches the rest.
const SEARCH_CHARS = 10000;
const PARKED_X = -10000;
const EDITOR_HEIGHT = 180;
// evdev KEY_E, KEY_P and KEY_Z + 8: the physical keys, whatever the layout
const KEYCODE_E = 26;
const KEYCODE_P = 33;
const KEYCODE_Z = 52;
const MARK = '<span background="#3584e4" background_alpha="45%">';

const findTools = () => Shell.AppSystem.get_default().lookup_app('io.github.MoatazTabl.Vstack.desktop');

/** Marked with a background: other styles would change the width, or break up joined letters. */
function markup(text, marks, skipped) {
    const chars = [...text];
    const escape = (start, end) => GLib.markup_escape_text(chars.slice(start, end).join('').toWellFormed(), -1);
    let result = '';
    let last = 0;
    for (const [start, end] of marks.map(mark => mark.map(place => place - skipped))) {
        result += `${escape(last, start)}${MARK}${escape(start, end)}</span>`;
        last = end;
    }
    return result + escape(last);
}

const Card = GObject.registerClass(
class VstackCard extends St.Button {
    _init(popup) {
        super._init({style_class: 'vstack-card', can_focus: false, x_expand: true});

        const box = new St.BoxLayout({style_class: 'vstack-card-box', x_expand: true});
        this._icon = new St.Icon({y_align: Clutter.ActorAlign.CENTER});
        this._label = new St.Label({
            style_class: 'vstack-text',
            x_expand: true,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._label.clutter_text.set({
            line_wrap: true,
            line_wrap_mode: Pango.WrapMode.WORD_CHAR,
            ellipsize: Pango.EllipsizeMode.END,
        });

        this._actions = new St.BoxLayout({style_class: 'vstack-actions'});
        this._order = new St.Button({
            style_class: 'vstack-order',
            can_focus: false,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._order.connect('clicked', () => popup.toggleOrder(this.index));
        this._order.connect('notify::hover', () => popup.showTip(this._order.hover ? this._order : null));
        const [left, right] = [0, 1].map(() => new St.BoxLayout({
            orientation: Clutter.Orientation.VERTICAL,
            y_align: Clutter.ActorAlign.CENTER,
        }));
        this._actions.add_child(left);
        this._actions.add_child(right);
        left.add_child(this._order);
        const action = (column, iconName, name, run) => {
            const button = new St.Button({
                style_class: 'vstack-action',
                icon_name: iconName,
                accessible_name: name,
                can_focus: false,
            });
            button.connect('clicked', () => run(this.index));
            button.connect('notify::hover', () => popup.showTip(button.hover ? button : null));
            column.add_child(button);
            return button;
        };
        this._pin = action(right, 'view-pin-symbolic', 'Pin', i => popup.togglePin(i));
        this._delete = action(right, 'user-trash-symbolic', 'Delete', i => popup.remove(i));
        this._plain = action(right, 'format-text-plaintext-symbolic', 'Paste as plain text',
            i => popup.activate(i, true));
        this._edit = action(left, 'document-edit-symbolic', 'Edit before pasting', i => popup.edit(i).catch(logError));

        box.add_child(this._icon);
        box.add_child(this._label);
        box.add_child(this._actions);
        this.set_child(box);
        this._box = box;

        this.connect('notify::hover', () => this._syncActions());
        this.connect('clicked', () => {
            const shift = Clutter.get_current_event()?.get_state() & Clutter.ModifierType.SHIFT_MASK;
            popup.activate(this.index, !!shift);
        });
    }

    /**
     * Show an item and return the card height for the given width.
     * `place` is its place in the paste order, or 0.
     * `secret` is missing if its text can be shown, or whether it is certain that it is a password or key.
     * `excerpt` is the part of the text to show and what to mark in it, or missing to show the start.
     */
    setItem(item, index, selected, width, place, secret, excerpt) {
        if (secret !== undefined) {
            const about = item.pinned ? 'Password or key' : secret ? 'Password or key, deleted soon' : 'Looks like a password';
            excerpt = {text: `${HIDDEN}\n${about}`, marks: []};
        }
        this.index = index;
        this._item = item;
        this._selected = selected;
        this._place = place;

        const full = excerpt?.text ?? item.text.slice(0, PREVIEW_CHARS);
        const text = full.replace(/^(\s*\n)+/, '');
        const skipped = full.length - text.length;  // only spaces, so characters are the same as units
        this._label.clutter_text.set_markup(markup(text, excerpt?.marks ?? [], skipped));
        if (Pango.find_base_dir(text, -1) === Pango.Direction.RTL)
            this._label.add_style_class_name('rtl');
        else
            this._label.remove_style_class_name('rtl');
        this.accessible_name = text;

        this._icon.visible = item.kind !== 'text';
        this._icon.style_class = item.kind === 'image' ? 'vstack-thumbnail' : 'vstack-file-icon';
        this._icon.icon_name = item.kind === 'image' ? 'image-x-generic-symbolic' : 'text-x-generic-symbolic';
        this._plain.visible = item.rich;

        if (selected)
            this.add_style_class_name('selected');
        else
            this.remove_style_class_name('selected');
        if (item.pinned)
            this._pin.add_style_class_name('pinned');
        else
            this._pin.remove_style_class_name('pinned');
        this._pin.accessible_name = item.pinned ? 'Unpin' : 'Pin';
        this._order.label = place ? `${place}` : '+';
        this._order.accessible_name = place ? 'Take out of the paste order' : 'Add to the paste order';
        if (place)
            this._order.add_style_class_name('placed');
        else
            this._order.remove_style_class_name('placed');
        this._syncActions();

        // Added up by hand: Clutter keeps stale size requests while the popup is hidden.
        const textHeight = this._textHeight(width);
        this._label.height = textHeight;
        const content = Math.max(textHeight, this._actions.get_preferred_height(-1)[1],
            this._icon.visible ? this._icon.get_preferred_height(-1)[1] : 0);
        [, this.height] = this.get_theme_node().adjust_preferred_height(content, content);
        return this.height;
    }

    /** Height of the first PREVIEW_LINES lines. Fonts differ per script, so CSS can't say. */
    _textHeight(cardWidth) {
        let width = this.get_theme_node().adjust_for_width(cardWidth);
        for (const actor of [this._icon, this._actions]) {
            if (actor.visible)
                width -= actor.get_preferred_width(-1)[1] + this._box.get_theme_node().get_length('spacing');
        }
        // A layout of our own: the label's is in physical pixels on scaled monitors.
        const layout = this._label.create_pango_layout(this._label.text);
        // Not clutter_text.get_font_description(): GJS frees its result wrongly and aborts the shell.
        layout.set_font_description(this._label.get_theme_node().get_font());
        layout.set_wrap(Pango.WrapMode.WORD_CHAR);
        layout.set_width(width * Pango.SCALE);
        const iter = layout.get_iter();
        for (let line = 1; line < PREVIEW_LINES && iter.next_line(); line++);
        return Math.ceil(iter.get_line_yrange()[1] / Pango.SCALE) + 2;  // room for rounding when scaled
    }

    // Opacity, not visibility: hovering must not reflow the card.
    _syncActions() {
        const active = this.hover || this._selected;
        for (const button of [this._delete, this._pin, this._plain, this._order, this._edit]) {
            const shown = active || (button === this._pin && this._item?.pinned) ||
                (button === this._order && this._place);
            button.opacity = shown ? 255 : 0;
            button.reactive = active;
        }
    }
});

export class Popup {
    /**
     * @param {History} history
     * @param {Sequence} sequence the paste order
     * @param {Function} onActivate called with the chosen item and whether to paste it as plain text
     * @param {Function} onSearch called with the query, resolves to matches from the full history
     * @param {Function} onLoad called with an item, resolves to the same with its whole text, or null
     * @param {Function} onEdited called with that item and what the user made of its text
     */
    constructor(look, history, sequence, onActivate, onSearch, onLoad, onEdited) {
        this._history = history;
        this._sequence = sequence;
        this._onActivate = onActivate;
        this._onSearch = onSearch;
        this._onLoad = onLoad;
        this._onEdited = onEdited;
        this._edited = null;  // the item whose text is in the editor
        this._found = [];  // matches from the full history
        this._items = [];  // what is shown: the history, or the search matches
        this._top = 0;
        this._selected = 0;
        this._grab = null;

        // A plain actor holds the focus: focusing a styled one restyles every card, several ms.
        this.panel = new Clutter.Actor({
            layout_manager: new Clutter.BinLayout(),
            reactive: true,
            x: PARKED_X,
            accessible_role: Atk.Role.DIALOG,
            accessible_name: 'Clipboard',
        });

        this._frame = new St.BoxLayout({
            style_class: 'vstack-panel',
            orientation: Clutter.Orientation.VERTICAL,
            x_expand: true,
            y_expand: true,
        });
        this.panel.add_child(this._frame);

        this._header = new St.BoxLayout({style_class: 'vstack-header'});
        this._title = new St.Label({
            text: 'Clipboard',
            style_class: 'vstack-title',
            x_expand: true,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._entry = new St.Entry({
            style_class: 'vstack-search',
            accessible_name: 'Search',
            x_expand: true,
            y_align: Clutter.ActorAlign.CENTER,
            visible: false,
        });
        this._entry.clutter_text.connect('text-changed', () => this._onSearchChanged());
        this._header.add_child(this._title);
        this._header.add_child(this._entry);
        // The window with the other modules, if the package has it.
        this._tools = new St.Button({
            icon_name: 'view-app-grid-symbolic', style_class: 'vstack-clear', can_focus: false,
            accessible_name: 'Network and system', visible: false,
        });
        this._tools.connect('clicked', () => {
            this.close();
            findTools()?.activate();
        });
        this._header.add_child(this._tools);
        this._clear = new St.Button({label: 'Clear all', style_class: 'vstack-clear', can_focus: false});
        this._clear.connect('clicked', () => this._clearAll());
        this._header.add_child(this._clear);

        this._empty = new St.Label({style_class: 'vstack-empty', x_align: Clutter.ActorAlign.CENTER});
        this._list = new St.BoxLayout({
            style_class: 'vstack-list',
            orientation: Clutter.Orientation.VERTICAL,
            clip_to_allocation: true,
        });
        this._cards = Array.from({length: POOL_SIZE}, () => new Card(this));
        this._cards.forEach(card => this._list.add_child(card));

        this._frame.add_child(this._header);
        this._frame.add_child(this._empty);
        this._frame.add_child(this._list);
        this._footer = new St.BoxLayout({style_class: 'vstack-footer', visible: false});
        this._start = new St.Button({style_class: 'vstack-start', can_focus: false, x_expand: true});
        this._start.connect('clicked', () => this._startOrder());
        const forget = new St.Button({label: 'Clear', style_class: 'vstack-forget', can_focus: false});
        forget.connect('clicked', () => this._sequence.cancel());
        this._footer.add_child(this._start);
        this._footer.add_child(forget);
        this._frame.add_child(this._footer);
        this._makeEditor();
        Main.uiGroup.add_child(this.panel);
        this._tip = new St.Label({style_class: 'vstack-tip', visible: false});
        Main.uiGroup.add_child(this._tip);

        this.panel.connect('captured-event', (_actor, event) => this._onCapturedEvent(event));
        this.panel.connect('scroll-event', (_actor, event) => this._onScroll(event));

        this._stSettings = St.Settings.get();
        this._stSettings.connectObject('notify::font-name', () => this._syncStyle(), this.panel);
        this._look = look;
        look.add(this._frame);
        this._themeContext = St.ThemeContext.get_for_stage(global.stage);
        this._themeContext.connectObject('notify::scale-factor', () => this._layout(), this.panel);
        this._syncStyle();

        this._warmUpId = GLib.idle_add(GLib.PRIORITY_LOW, () => {
            this._warmUpId = 0;
            this._warmUp();
            return GLib.SOURCE_REMOVE;
        });
    }

    _makeEditor() {
        this._editor = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL, visible: false, y_expand: true});
        this._field = new St.Entry({style_class: 'vstack-field', accessible_name: 'Edit', x_expand: true});
        const text = this._field.clutter_text;
        text.set({
            single_line_mode: false,
            activatable: false,
            line_wrap: true,
            line_wrap_mode: Pango.WrapMode.WORD_CHAR,
        });
        const box = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL});
        box.add_child(this._field);
        const view = new St.ScrollView({
            style_class: 'vstack-editor',
            child: box,
            hscrollbar_policy: St.PolicyType.NEVER,
            overlay_scrollbars: true,
            y_expand: true,
        });
        text.connect('cursor-changed', () => {  // it stays in view
            const {vadjustment} = view;
            const {origin, size} = text.get_cursor_rect();
            const top = origin.y;
            const bottom = top + size.height + this._field.height - text.height;
            vadjustment.value = Math.max(bottom - vadjustment.page_size, Math.min(vadjustment.value, top));
        });
        const buttons = new St.BoxLayout({style_class: 'vstack-footer'});
        const paste = new St.Button({label: 'Paste', style_class: 'vstack-start', can_focus: false, x_expand: true});
        paste.connect('clicked', () => this._pasteEdited());
        const cancel = new St.Button({label: 'Cancel', style_class: 'vstack-forget', can_focus: false});
        cancel.connect('clicked', () => this._stopEditing());
        this._mark = new St.Button({style_class: 'vstack-forget', can_focus: false});
        this._mark.connect('clicked', () => {
            const item = this._edited;
            this._stopEditing();
            this._history.mark(item, !this._history.secrets.has(item.id));
        });
        buttons.add_child(paste);
        buttons.add_child(this._mark);
        buttons.add_child(cancel);
        this._editor.add_child(view);
        this._editor.add_child(buttons);
        this._frame.add_child(this._editor);
    }

    /** Paint once, practically invisible, so the first real open finds warm caches. */
    _warmUp() {
        if (this._grab)
            return;
        this.panel.opacity = 1;
        this.panel.set_position(0, 0);
        this._warmPaintId = global.stage.connect('after-paint', (_stage, view) => {
            if (!this.panel.peek_stage_views().includes(view))
                return;
            this._cancelWarmUp();
            if (!this._grab)
                this.panel.x = PARKED_X;
        });
    }

    _cancelWarmUp() {
        if (this._warmUpId)
            GLib.source_remove(this._warmUpId);
        if (this._warmPaintId)
            global.stage.disconnect(this._warmPaintId);
        this._warmUpId = this._warmPaintId = 0;
        this.panel.opacity = 255;
    }

    destroy() {
        this.close();
        this._cancelPaintTimer();
        this._cancelWarmUp();
        this._stSettings.disconnectObject(this.panel);
        this._themeContext.disconnectObject(this.panel);
        this.panel.destroy();
        this._tip.destroy();
    }

    /** Name an icon while the pointer is on it, or none. */
    showTip(button) {
        this._tip.visible = button !== null && this.isOpen;
        if (!this._tip.visible)
            return;
        this._tipButton = button;
        this._tip.text = button.accessible_name;
        const [x, y] = button.get_transformed_position();
        const [width, height] = this._tip.get_size();
        const {index} = Main.layoutManager.currentMonitor;
        const area = Main.layoutManager.getWorkAreaForMonitor(index);
        const left = Math.min(x + (button.width - width) / 2, area.x + area.width - width);
        const below = y + button.height;
        this._tip.set_position(Math.round(Math.max(area.x, left)),
            Math.round(below + height <= area.y + area.height ? below : y - height));
    }

    /** Show the current history. While open, keep the selected item selected. */
    refresh() {
        const selected = this.isOpen ? this._items[this._selected] : null;
        this._filter();
        const index = this._items.indexOf(selected);
        this._selected = index >= 0 ? index : Math.max(0, Math.min(this._selected, this._items.length - 1));
        this._top = Math.min(this._top, this._selected);
        this._layout();
    }

    _reset() {
        this._stopEditing();
        this._top = 0;
        this._selected = 0;
        this._found = [];
        this._entry.text = '';
        this._entry.hide();
        this._title.show();
        this.refresh();
    }

    _filter() {
        const terms = this._entry.text.toLowerCase().split(/\s+/).filter(term => term);
        this._items = this._history.items;
        this._excerpts = new Map();
        if (terms.length) {
            const matches = this._items.filter(item => {
                const text = item.text.slice(0, SEARCH_CHARS).toLowerCase();
                return terms.every(term => text.includes(term));
            });
            // The daemon knows where the matches are, in recent items too.
            this._excerpts = new Map(this._found.filter(({text}) => text).map(item => [item.id, item]));
            const known = new Map(this._items.map(item => [item.id, item]));
            const more = this._found.map(item => known.get(item.id) ?? item).filter(item => !matches.includes(item));
            this._items = [...matches, ...more];
        }
        this._empty.text = terms.length ? 'No matches' : 'Nothing copied yet';
    }

    _onSearchChanged() {
        if (!this._entry.visible)
            return;
        if (!this._entry.text) {
            this._entry.hide();
            this._title.show();
            this.panel.grab_key_focus();
        }
        this._top = 0;
        this._selected = 0;
        this._found = [];
        this._filter();
        this._layout();
        this._searchAll();
    }

    /** Ask for matches from the full history. */
    _searchAll() {
        const query = this._entry.text;
        if (!query.trim())
            return;
        this._onSearch(query).then(found => {
            if (!this.isOpen || this._entry.text !== query)
                return;
            this._found = found;
            this.refresh();
        }).catch(() => {});  // the daemon is down: recent items only
    }

    get isOpen() {
        return this._grab !== null;
    }

    toggle() {
        if (!this.isOpen)
            this.open();
        else if (this._pointerIsAway())
            this._place();  // what was typed and selected stays
        else
            this.close();
    }

    open() {
        const start = GLib.get_monotonic_time();

        this._cancelWarmUp();
        this._grab = Main.pushModal(this.panel, {actionMode: Shell.ActionMode.POPUP});

        this._place();
        this.panel.grab_key_focus();

        this._logFirstPaint(start);
    }

    /** Put the panel beside the pointer. */
    _place() {
        const [x, y] = global.get_pointer();
        const {index} = Main.layoutManager.currentMonitor;
        const [width, height] = this.panel.get_size();
        const position = placePopup({x, y}, {width, height},
            Main.layoutManager.getWorkAreaForMonitor(index), POINTER_GAP * this._scale);
        this.panel.set_position(position.x, position.y);
        this._origin = [x, y];
    }

    /** Whether the pointer left the place that the panel was put beside, and isn't on the panel. */
    _pointerIsAway() {
        const [x, y] = global.get_pointer();
        const {x: left, y: top, width, height} = this.panel;
        const onPanel = x >= left && x < left + width && y >= top && y < top + height;
        return !onPanel && Math.hypot(x - this._origin[0], y - this._origin[1]) > MOVED * this._scale;
    }

    close() {
        if (!this._grab)
            return;
        // Parked off-screen, not hidden: showing it again would cost several ms.
        this.panel.x = PARKED_X;
        Main.popModal(this._grab);
        this._grab = null;
        this.showTip(null);
        if (!this._sequence.running)
            this._sequence.cancel();
        this._reset();  // lay out now, so the next open only has to show
    }

    activate(index, plain) {
        const item = this._items[index];
        this.close();
        this._onActivate(item, plain);
    }

    remove(index) {
        const item = this._items[index];
        this._found = this._found.filter(other => other.id !== item.id);
        this._history.remove(item);
    }

    /** Change the text of an item before it is pasted. */
    async edit(index) {
        const item = await this._onLoad(this._items[index]);
        if (!item || !this.isOpen || this._edited)
            return;
        this._edited = item;
        this._field.text = item.text;
        this._mark.label = this._history.secrets.has(item.id) ? 'Not a password' : 'It\'s a password';
        this._layout();
        this._field.clutter_text.set_selection(0, 0);
        this._field.grab_key_focus();
    }

    _stopEditing() {
        if (!this._edited)
            return;
        this._edited = null;
        this._field.text = '';
        this._layout();
        if (this.isOpen)
            (this._entry.visible ? this._entry : this.panel).grab_key_focus();
    }

    _pasteEdited() {
        const [item, text] = [this._edited, this._field.text];
        if (!text.trim())
            return;
        this.close();
        this._onEdited(item, text);
    }

    _clearAll() {
        this._found = this._found.filter(item => item.pinned);
        this._history.clear();
    }

    /** Bring back what was deleted last. */
    _undo() {
        if (this._history.undo())
            this._searchAll();
    }

    /** Add an item to the paste order, or take it out. */
    toggleOrder(index) {
        this._sequence.toggle(this._items[index]);
    }

    _startOrder() {
        this._sequence.start();
        this.close();
    }

    togglePin(index) {
        this._history.togglePin(this._items[index]);
    }

    get _scale() {
        return this._themeContext.scale_factor;
    }

    _syncStyle() {
        const font = Pango.FontDescription.from_string(this._stSettings.font_name);
        this._frame.style = `font-family: "${font.get_family()}"; font-size: ${font.get_size() / Pango.SCALE}pt;`;
        this._layout();
    }

    /** Size the panel for the current items, then draw the visible cards. */
    _layout() {
        const width = WIDTH * this._scale;
        const editing = this._edited !== null;
        this._header.visible = !editing;
        this._editor.visible = editing;
        this._empty.visible = !editing && this._items.length === 0;
        this._list.visible = !editing && this._items.length > 0;
        this._footer.visible = !editing && this._sequence.length > 0;
        this._start.label = `Paste ${this._sequence.length} in order`;

        if (editing) {
            const height = this._frame.get_theme_node().adjust_preferred_height(0, 0)[1];
            this.panel.set_size(width, height + EDITOR_HEIGHT * this._scale);
            this.showTip(null);
            return;
        }
        this._list.height = 0;
        const [, chrome] = this._frame.get_preferred_height(width);
        this._viewport = MAX_HEIGHT * this._scale - chrome;
        this._cardWidth = this._frame.get_theme_node().adjust_for_width(width);
        const listHeight = Math.min(this._render(), this._viewport);
        this._list.height = listHeight;
        this.panel.set_size(width, chrome + listHeight);
        // The icon under the pointer may be gone now, or do something else.
        if (this._tip.visible && !this._tipButton.mapped)
            this.showTip(null);
        else if (this._tip.visible)
            this._tip.text = this._tipButton.accessible_name;
    }

    /** Draw the cards from this._top down and return their total height. */
    _render() {
        const clearable = this._history.items.some(item => !item.pinned);
        this._clear.opacity = clearable ? 255 : 0;
        this._clear.reactive = clearable;
        this._tools.visible = findTools() !== null;

        let height = this._draw(this._top);
        // At the end of the list, fill the gap from above and align to the bottom.
        let first = this._top;
        const atEnd = this._lastFull >= this._items.length - 1;
        while (atEnd && height < this._viewport && first > 0)
            height = this._draw(--first);
        if (height <= this._viewport)
            this._top = first;
        const shift = first < this._top ? this._viewport - height : 0;
        this._cards.forEach(card => (card.translation_y = shift));
        if (shift)
            this._lastFull = this._items.length - 1;
        return height;
    }

    _draw(first) {
        const spacing = this._list.get_theme_node().get_length('spacing');
        let y = 0;
        this._lastFull = first;
        this._cards.forEach((card, i) => {
            const index = first + i;
            card.visible = index < this._items.length && (y < this._viewport || first < this._top);
            if (!card.visible)
                return;
            y += card.setItem(this._items[index], index, index === this._selected, this._cardWidth,
                this._sequence.place(this._items[index].id), this._history.secrets.get(this._items[index].id),
                this._excerpts.get(this._items[index].id));
            if (y <= this._viewport)
                this._lastFull = index;
            y += spacing;
        });
        return Math.max(0, y - spacing);
    }

    _select(index) {
        if (index < 0 || index >= this._items.length)
            return;
        this._selected = index;
        this._top = Math.min(this._top, index);
        this._render();
        while (this._lastFull < index && this._top < index) {
            this._top++;
            this._render();
        }
    }

    _scrollBy(step) {
        if (step < 0 ? this._top === 0 : this._lastFull >= this._items.length - 1)
            return;
        this._top += step;
        this._render();
    }

    _onCapturedEvent(event) {
        const type = event.type();
        if (type === Clutter.EventType.KEY_PRESS)
            return this._onKeyPress(event);
        if (type !== Clutter.EventType.BUTTON_PRESS && type !== Clutter.EventType.TOUCH_BEGIN)
            return Clutter.EVENT_PROPAGATE;
        if (this.panel.contains(global.stage.get_event_actor(event)))
            return Clutter.EVENT_PROPAGATE;
        this.close();
        return Clutter.EVENT_STOP;
    }

    _onScroll(event) {
        // A wheel notch arrives twice: as itself and as an emulated copy.
        if (event.get_flags() & Clutter.EventFlags.FLAG_POINTER_EMULATED)
            return Clutter.EVENT_STOP;

        const direction = event.get_scroll_direction();
        if (direction === Clutter.ScrollDirection.UP) {
            this._scrollBy(-1);
        } else if (direction === Clutter.ScrollDirection.DOWN) {
            this._scrollBy(1);
        } else if (direction === Clutter.ScrollDirection.SMOOTH) {
            // Touchpads send fractions of a step.
            this._scrollRest = (this._scrollRest ?? 0) + event.get_scroll_delta()[1];
            const step = Math.trunc(this._scrollRest);
            this._scrollRest -= step;
            for (let i = 0; i < Math.abs(step); i++)
                this._scrollBy(Math.sign(step));
        }
        return Clutter.EVENT_STOP;
    }

    _onKeyPress(event) {
        const state = event.get_state();
        if (this._edited)
            return this._onEditorKey(event.get_key_symbol(), state);
        if (event.get_key_code() === KEYCODE_E && state & Clutter.ModifierType.CONTROL_MASK) {
            if (this._items.length)
                this.edit(this._selected).catch(logError);
            return Clutter.EVENT_STOP;
        }
        if (event.get_key_code() === KEYCODE_P && state & Clutter.ModifierType.CONTROL_MASK) {
            if (this._items.length)
                this.togglePin(this._selected);
            return Clutter.EVENT_STOP;
        }
        if (event.get_key_code() === KEYCODE_Z && state & Clutter.ModifierType.CONTROL_MASK) {
            this._undo();
            return Clutter.EVENT_STOP;
        }

        switch (event.get_key_symbol()) {
        case Clutter.KEY_Escape:
            this.close();
            break;
        case Clutter.KEY_Up:
            this._select(this._selected - 1);
            break;
        case Clutter.KEY_Down:
            this._select(this._selected + 1);
            break;
        case Clutter.KEY_Delete:
            if (state & Clutter.ModifierType.CONTROL_MASK && state & Clutter.ModifierType.SHIFT_MASK)
                this._clearAll();
            else if (this._items.length)
                this.remove(this._selected);
            break;
        case Clutter.KEY_Return:
        case Clutter.KEY_KP_Enter:
            if (state & Clutter.ModifierType.CONTROL_MASK) {
                if (this._items.length)
                    this.toggleOrder(this._selected);
            } else if (this._sequence.length && !(state & Clutter.ModifierType.SHIFT_MASK)) {
                this._startOrder();
            } else if (this._items.length) {
                this.activate(this._selected, !!(state & Clutter.ModifierType.SHIFT_MASK));
            }
            break;
        default:
            return this._startSearch(event, state);
        }
        return Clutter.EVENT_STOP;
    }

    _onEditorKey(key, state) {
        const isEnter = key === Clutter.KEY_Return || key === Clutter.KEY_KP_Enter;
        const text = this._field.clutter_text;
        if (key === Clutter.KEY_Escape) {
            this._stopEditing();
        } else if (isEnter && state & Clutter.ModifierType.SHIFT_MASK) {
            text.delete_selection();
            text.insert_unichar('\n');
        } else if (isEnter) {
            this._pasteEdited();
        } else {
            return Clutter.EVENT_PROPAGATE;
        }
        return Clutter.EVENT_STOP;
    }

    _startSearch(event, state) {
        const char = Clutter.keysym_to_unicode(event.get_key_symbol());
        const typing = char > 0x20 &&
            !(state & (Clutter.ModifierType.CONTROL_MASK | Clutter.ModifierType.MOD1_MASK | Clutter.ModifierType.MOD4_MASK));
        if (this._entry.visible || !typing)
            return Clutter.EVENT_PROPAGATE;
        this._title.hide();
        this._entry.show();
        const text = this._entry.clutter_text;
        text.grab_key_focus();
        if (text.set_input_interceptor)  // GNOME 51 ignores events that are passed on
            text.insert_unichar(String.fromCodePoint(char));
        else
            text.event(event, false);
        return Clutter.EVENT_STOP;
    }

    _cancelPaintTimer() {
        if (this._paintId)
            global.stage.disconnect(this._paintId);
        this._paintId = 0;
    }

    /** Log hotkey handler to first paint, for the monitor that shows the popup. */
    _logFirstPaint(start) {
        this._cancelPaintTimer();
        const ready = GLib.get_monotonic_time();
        this._paintId = global.stage.connect('after-paint', (_stage, view) => {
            if (!this.panel.peek_stage_views().includes(view))
                return;
            this._cancelPaintTimer();
            this.lastPaintMs = (GLib.get_monotonic_time() - start) / 1000;
            console.log(`Vstack: first paint ${this.lastPaintMs.toFixed(2)} ms ` +
                `(own code ${((ready - start) / 1000).toFixed(2)} ms)`);
        });
    }
}

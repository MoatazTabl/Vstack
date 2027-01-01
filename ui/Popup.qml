import QtQuick
import Vstack
import "position.mjs" as Position
import "designs.mjs" as Designs
import "packs.mjs" as Packs

// Covers a whole screen, so it sees where the mouse is and catches clicks beside the popup.
Item {
    id: root

    property bool open: false
    // The screen that the user picked, if it is there. Empty for the one with the mouse.
    property string pickedScreen
    readonly property string wantedScreen: open && Ui.screens().includes(pickedScreen) ? pickedScreen : ""
    // Whether the panel is in its place. Before, nothing is shown.
    property bool placed: false
    // A clip was chosen. The popup is gone, but the window stays until every key is up: they would
    // reach the app, and turn Ctrl+V into something else.
    property bool chosen: false
    // Whether the chosen clip is on the clipboard.
    property bool offered: false
    // Where the mouse is if it isn't on a panel, and where it was when the panel was placed.
    property var pointer: null
    property var origin: null
    property point corner
    property var info: ({
            tab: 0,
            empty: true,
            clearable: false,
            ordered: 0
        })
    // When the pause ends, or 0. `pauseLeft` is what the footer shows.
    property real pauseEnd: 0
    property int pauseLeft: -1
    // Whether an update has to be finished.
    property bool outdated: false
    // How many clips can still be brought back.
    property int undoable: 0
    // Whether the user moved the selection, typed or opened something since the popup opened. Until then the newest
    // clip is selected, also if it arrives late.
    property bool touched: false
    property string keptId
    property int keptIndex: 0
    readonly property var current: panel.current
    // It stays where it is when more matches arrive.
    readonly property string currentId: current?.id ?? ""
    onCurrentIdChanged: {
        if (panel.query)
            tell("select", {
                id: currentId
            });
    }

    // The shortcut closes an open popup, but moves it if the mouse went further away than this.
    readonly property int moved: 24

    function tell(what: string, more: var): var {
        return Ui.call(Object.assign({
            do: what
        }, more));
    }

    // Everything is drawn once at the start, too faint to see.
    property int warming: 0

    // How the design draws its parts.
    Loader {
        id: look
    }

    function warmUp(): void {
        warming = 1;
        preview.moves = false;
        preview.progress = 0.6;
        Ui.warmUp();
    }

    function toggle(): void {
        Ui.coolDown();
        if (!open) {
            open = true;
            placed = chosen = offered = touched = false;
            pointer = origin = null;
            panel.takeKeys();
            tell("open");
            Ui.show(wantedScreen);
            const mouse = Ui.mouse();
            if (mouse) {
                tell("times");
                const screen = wantedScreen || mouse.screen;
                Ui.showOn(screen, Theme.seeThrough);
                if (screen === mouse.screen)
                    place(mouse);
                else
                    placeInMiddle();
            } else {
                noMouse.isDrawn = false;
                noMouse.restart();
            }
            return;
        }
        pointer = Ui.mouse() ?? pointer;
        const stays = wantedScreen && pointer?.screen && pointer.screen !== wantedScreen;
        if (!chosen && placed && pointer && !stays && isAway()) {
            // What was typed and selected stays.
            placed = false;
            preview.reset();
            if (pointer.screen)
                Ui.showOn(pointer.screen, Theme.seeThrough);
            place(Ui.mouse() ?? {
                x: pointer.x,
                y: pointer.y
            });
        } else {
            close(false);
        }
    }
    function isAway(): bool {
        return pointer.screen !== origin.screen || Math.hypot(pointer.x - origin.x, pointer.y - origin.y) > moved;
    }
    function place(at: var): void {
        const size = {
            width: Theme.panelWidth,
            height: panel.fullHeight
        };
        const area = {
            x: 0,
            y: 0,
            width: root.width,
            height: root.height
        };
        const place = Position.placePopup(at, size, area, 8);
        corner = Qt.point(place.x, place.y);
        origin = at;
        placed = true;
        blur();
        if (Theme.bend && Ui.system === "KDE")
            Ui.lookBehind();
        panel.fanned();
        Ui.placed();
        askForMore();
    }
    // Where the mouse isn't on this screen, or isn't known.
    function placeInMiddle(): void {
        place({
            x: (root.width - Theme.panelWidth) / 2 - 8,
            y: (root.height - panel.fullHeight) / 2
        });
    }
    // `interrupted` if something else took the keyboard. Then it keeps that.
    function close(interrupted: bool): void {
        if (!open)
            return;
        open = false;
        placed = false;
        noMouse.stop();
        stuck.stop();
        blur();
        Ui.hide();
        // Everything is ready for the next time.
        preview.reset();
        panel.acting = panel.held = false;
        revealed = coded = wanted = "";
        panel.clear();
        tell("reset", {
            restore: !interrupted
        });
        panel.selected = panel.offset = 0;
    }

    // The panel may have grown since it was placed.
    function blur(): void {
        const areas = [];
        if (placed && !chosen && Theme.seeThrough) {
            areas.push([panel.x, panel.y, panel.width, panel.height, Theme.radius, Theme.bend]);
            if (preview.done)
                areas.push([preview.x, preview.y, preview.width, preview.height, Theme.radius, Theme.bend]);
        }
        Ui.blur(areas);
    }

    function select(index: int): void {
        touched = true;
        panel.selected = Math.max(0, Math.min(index, panel.count - 1));
    }
    // Scroll as little as possible to see the selected clip.
    function reveal(): void {
        const top = Ui.rows.top(panel.selected);
        let offset = Math.min(panel.offset, Math.max(0, Ui.rows.height - Theme.clipsHeight));
        if (top < offset || panel.selected === 0)
            offset = top - (panel.current?.day ? Theme.dayHeight : 0);
        panel.offset = Math.max(offset, top + Theme.pitch - Theme.clipsHeight, 0);
    }
    function scroll(rows: int): void {
        if (panel.acting || !current)
            return;
        touched = true;
        const within = (value, low, high) => Math.max(low, Math.min(value, high));
        const offset = within(panel.offset + rows * Theme.pitch, 0, Math.max(0, Ui.rows.height - Theme.clipsHeight));
        if (preview.open) {
            // The preview keeps its clip, so the list stays where that is visible.
            const top = Ui.rows.top(panel.selected);
            panel.offset = Math.max(0, within(offset, top + Theme.pitch - Theme.clipsHeight, top));
        } else {
            panel.offset = offset;
            const [first, after] = [Ui.rows.firstFrom(offset), Ui.rows.firstFrom(offset + Theme.clipsHeight - Theme.pitch + 1)];
            panel.selected = within(panel.selected, first, Math.max(first, after - 1));
        }
    }
    // Older clips are loaded before the end of the list is reached.
    function askForMore(): void {
        if (placed && info.more && Ui.rows.height - panel.offset < 3 * Theme.clipsHeight)
            tell("more");
    }

    // The password or key that is shown, because the user wants that.
    property string revealed
    // The clip that the preview shows as a QR code.
    property string coded
    // The clip to edit once it is loaded.
    property string wanted

    // Change the text of the selected clip before it is pasted.
    function edit(): void {
        if (chosen || preview.editing || !current)
            return;
        const id = current.id;
        const reply = tell("edit", {
            id: id
        });
        wanted = reply?.loading ? id : "";
        if (!reply)
            return;
        panel.acting = false;
        showPreview(true);
        if (!wanted)
            preview.edit(id, reply.text);
    }
    function stopEditing(): void {
        if (!preview.editing)
            return;
        preview.editing = false;
        panel.takeKeys();
        loadPreview();
    }

    function showPreview(show: bool): void {
        if (!show) {
            stopEditing();
            coded = "";
        }
        if (!placed || preview.open === show || !current)
            return;
        touched = true;
        if (show && preview.progress === 0) {
            preview.clipY = Ui.rows.top(panel.selected) - panel.offset;
            const needed = Theme.previewGap + Theme.previewWidth;
            const [left, right] = [corner.x, root.width - corner.x - Theme.panelWidth];
            // On the side where the text ends, unless there is more room on the other one.
            preview.mirrored = Theme.rtl ? !(left < needed && right > left) : right < needed && left > right;
            // What is missing on that side, and below.
            const missing = Math.max(0, needed - (preview.mirrored ? left : right));
            preview.shift = Qt.point(preview.mirrored ? missing : -missing, Math.min(Math.max(0, root.height - Theme.panelHeight), panel.y) - panel.y);
        }
        preview.open = show;
        if (show)
            loadPreview();
    }
    function loadPreview(): void {
        if (!preview.open || !current || preview.editing)
            return;
        const isNew = preview.shown?.id !== current.id;
        preview.copy = current;
        if (coded !== current.id)
            coded = "";
        preview.shown = coded ? tell("qr", {
            id: coded
        }) : tell("preview", {
            id: current.id,
            show: revealed === current.id
        });
        if (isNew) {
            preview.lines = [];
            preview.zoomed = false;
            preview.scrollToStart();
        }
    }
    function act(show: bool): void {
        showPreview(false);
        if (show && !current)
            return;
        touched = true;
        panel.action = 0;
        panel.acting = show;
    }

    // Paste the selected clip: "rich", "plain", "special", "lines", "edited" or "text".
    function choose(how: string, more: var): void {
        const id = how === "edited" ? preview.editedId : current?.id;
        if (chosen || !id)
            return;
        chosen = true;
        blur();
        Ui.takeRepeats();
        stuck.restart();
        tell("choose", Object.assign({
            id: id,
            how: how
        }, more));
        finish();
    }
    // What to do once KDE lets another window come to the front.
    property var opening: null
    function openWindow(open: var): void {
        if (chosen || opening)
            return;
        opening = open;
        Ui.askForToken();
    }
    function openCurrent(): void {
        const copy = current;
        if (["link", "file", "image"].includes(copy?.kind))
            openWindow(token => tell(copy.kind === "link" ? "link" : "locate", {
                    id: copy.id,
                    token: token
                }));
    }
    function openSettings(): void {
        openWindow(token => tell("settings", {
                token: token
            }));
    }
    // Add the selected clip to the paste order, or take it out.
    function order(): void {
        touched = true;
        if (current)
            tell("order", {
                id: current.id
            });
    }
    function choosePreview(): void {
        if (preview.editing) {
            if (preview.edited.trim())
                choose("edited", {
                    text: preview.edited
                });
        } else if (preview.open && preview.lines.length)
            choose("lines", {
                lines: [...preview.lines].sort((a, b) => a - b)
            });
        else
            choose("rich");
    }
    function finish(): void {
        if (open && chosen && offered && Ui.keysUp()) {
            close(false);
            tell("paste");
        }
    }

    function pick(action: string): void {
        // The actions can still be clicked while they disappear.
        if (!panel.acting || !current)
            return;
        if (action === "special" || action === "plain" || action === "clean" || action === "path") {
            choose(action);
        } else if (action === "open") {
            openCurrent();
        } else if (action === "edit") {
            edit();
        } else if (action === "sharecopy") {
            const id = current.id;
            openWindow(token => tell("sharecopy", {
                    id: id,
                    token: token
                }));
        } else if (action === "qr") {
            panel.acting = false;
            coded = current.id;
            showPreview(true);
        } else {
            const id = current.id;
            panel.acting = false;
            if (action === "hide" || action === "show")
                tell("mark", {
                    id: id,
                    secret: action === "hide"
                });
            else if (action === "save")
                tell("save", {
                    id: id,
                    time: Qt.formatDateTime(new Date(), "yyyy-MM-dd hh.mm.ss")
                });
            else
                tell(action, {
                    id: id
                });
        }
    }
    // Each paste gives the next clip of the order from now on.
    function start(): void {
        tell("start");
        close(false);
    }
    function setPause(how: string): void {
        tell(how);
    }

    onCurrentChanged: {
        if (wanted !== current?.id)
            wanted = "";
        loadPreview();
    }

    // Messages from the Rust side
    // The other windows are blurred by themselves.
    readonly property string glassState: Theme.seeThrough + "," + Theme.designId + "," + Theme.bend

    onGlassStateChanged: {
        blur();
        // Once the windows know it too.
        Qt.callLater(() => Ui.blurWindows(Theme.seeThrough));
    }

    Connections {
        // The system still has to tell where the mouse is. This takes no longer than that.
        function onWaiting(): void {
            noMouse.isDrawn = true;
            if (root.open && !root.placed)
                noMouse.restart();
            root.tell("times");
        }
        function onDismissed(): void {
            root.close(false);
        }
        function onInterrupted(): void {
            root.close(true);
        }
        function onToken(token: string): void {
            const opening = root.opening;
            root.opening = null;
            if (!opening || !root.open)
                return;
            opening(token);
            root.close(true); // the other window takes the keyboard
        }
        function onRecorded(key: int): void {
            root.tell("shortcut", {
                key: key,
                force: false
            });
        }
        function onWelcomed(): void {
            root.tell("welcomed");
        }
        function onNextClicked(): void {
            if (!root.open)
                root.toggle();
        }
        function onWarm(): void {
            root.warming = 2;
            preview.reset();
        }
        function onElsewhere(screen: string, point: point): void {
            if (!root.open)
                return;
            if (!root.placed && screen && root.wantedScreen) {
                root.placeInMiddle();
            } else if (!root.placed && screen) {
                Ui.showOn(screen, Theme.seeThrough);
                root.place({
                    x: point.x,
                    y: point.y
                });
            } else {
                root.pointer = screen ? {
                    screen: screen,
                    x: point.x,
                    y: point.y
                } : null;
            }
        }
        function onReceived(message: var): void {
            if (message.rows) {
                root.info = message;
                const restart = message.restart || !root.open;
                const index = restart || !root.touched ? 0 : Ui.rows.indexOf(root.keptId);
                panel.selected = index >= 0 ? index : Math.max(0, Math.min(root.keptIndex, panel.count - 1));
                if (restart)
                    panel.offset = 0;
                root.reveal();
                root.askForMore();
                if (panel.count === 0) {
                    if (!preview.editing)
                        preview.open = false;
                    panel.acting = false;
                }
            }
            if (message.undo !== undefined) {
                root.undoable = message.undo?.count ?? 0;
                undoEnds.interval = message.undo?.left ?? 0;
                undoEnds.restart();
            }
            if (message.next !== undefined)
                Ui.showNext(message.next);
            if (message.traffic)
                Ui.traffic = message.traffic;
            if (message.usage)
                Ui.usage = message.usage;
            if (message.monitor)
                Ui.monitor = message.monitor;
            if (message.devices) {
                Ui.devices = message.devices;
                Ui.devicesScanned();
            }
            if (message.driveTest)
                Ui.driveTest = message.driveTest;
            if (message.autostart)
                Ui.autostart = message.autostart;
            if (message.acted !== undefined)
                Ui.trouble = message.acted;
            if (message.speedTest)
                Ui.speedTest = message.speedTest;
            if (message.share !== undefined) {
                Ui.share = message.share ?? {};
                Ui.showIncoming(Ui.share.card ?? null);
            }
            if (message.send !== undefined)
                Ui.showSend(message.send);
            if (message.home !== undefined)
                Ui.showHome(message.home);
            if (message.pause !== undefined) {
                Ui.paused = message.pause;
                root.pauseEnd = message.pause > 0 ? Date.now() + message.pause * 1000 : 0;
                root.pauseLeft = message.pause > 0 ? Math.ceil(message.pause / 60) : message.pause;
            }
            if (message.ready && root.warming === 0 && !root.open)
                root.warmUp();
            if (message.arabic !== undefined) {
                Theme.rtl = message.arabic;
                Ui.speak(message.arabic);
            }
            if (message.glass)
                Theme.glassKind = message.glass;
            if (message.design && message.design !== Theme.designId) {
                const design = Designs.find(message.design);
                Ui.loadFonts(design.fonts);
                Theme.look = null;
                Theme.designId = design.id;
                look.source = design.look ? design.look + ".qml" : "";
                Theme.look = look.item;
            }
            if (message.screen !== undefined)
                root.pickedScreen = message.screen;
            if (message.calm !== undefined)
                Theme.calm = message.calm;
            if (message.light !== undefined)
                Theme.wantsLight = message.light;
            if (message.ownPacks !== undefined)
                Theme.ownPacks = message.ownPacks.map(({id, pack}) => Packs.fromFile(id, pack)).filter(pack => pack);
            if (message.pack !== undefined)
                Theme.packId = message.pack;
            if (message.settings)
                Ui.showSettings(message.settings);
            if (message.update && Ui.settings.update)
                Ui.settings = Object.assign({}, Ui.settings, {
                    update: message.update
                });
            if (message.excluded)
                Ui.settings = Object.assign({}, Ui.settings, {
                    excluded: message.excluded
                });
            if (message.apps)
                Ui.apps = message.apps;
            if (message.shortcut)
                Ui.shortcut = message.shortcut;
            if (message.welcome)
                Ui.showWelcome(message.welcome);
            if (message.shelf !== undefined)
                Ui.showShelf(message.shelf);
            if (message.outdated !== undefined)
                root.outdated = message.outdated;
            if (message.toggle)
                root.toggle();
            if (message.copied) {
                // The open popup shows it in the list.
                if (!root.open)
                    Ui.showDrop(Qt.point(message.copied[0], message.copied[1]));
            }
            if (message.loaded && message.loaded === root.current?.id) {
                root.loadPreview();
                if (message.loaded === root.wanted)
                    root.edit();
            }
            if (message.offered) {
                root.offered = true;
                root.finish();
            }
            if (message.close)
                root.close(false);
        }
        function onRowsComing(): void {
            root.keptIndex = panel.selected;
            root.keptId = root.current?.id ?? "";
        }

        target: Ui
    }

    // Wayland tells where the mouse is once a window of ours is under it. Without a mouse it never does.
    Timer {
        id: noMouse

        // The first picture can take longer than this on a slow computer, and only then the window is there.
        property bool isDrawn: false

        interval: 100

        onTriggered: {
            if (!root.open || root.placed || (Ui.isVisible() && !isDrawn))
                return;
            if (!Ui.isVisible())
                Ui.showOn("", Theme.seeThrough);
            root.placeInMiddle();
        }
    }
    Timer {
        interval: 5
        repeat: true
        running: root.chosen && root.open && root.offered

        onTriggered: root.finish()
    }
    // Close without pasting if a key seems stuck. The clip can still be pasted by hand.
    Timer {
        id: stuck

        interval: 1000
        repeat: true

        // Really held, if it repeats. It would do that in the app too.
        onTriggered: if (Ui.takeRepeats() === 0)
            root.close(false)
    }
    Timer {
        interval: 1000
        repeat: true
        running: root.open && root.pauseEnd > 0

        onTriggered: {
            const left = (root.pauseEnd - Date.now()) / 1000;
            root.pauseLeft = left > 0 ? Math.ceil(left / 60) : -1;
        }
    }

    Timer {
        id: undoEnds

        onTriggered: root.undoable = 0
    }

    Item {
        id: keys

        readonly property int physicalE: 26
        readonly property int physicalO: 32
        readonly property int physicalP: 33
        readonly property int physicalQ: 24
        readonly property int physicalS: 39
        readonly property int physicalComma: 59
        readonly property int physicalZ: 52

        function isPin(event: var): bool {
            return (event.modifiers & Qt.ControlModifier) && Ui.keyPlace() === physicalP;
        }

        Keys.onPressed: event => {
            panel.held = event.isAutoRepeat;
            event.accepted = root.chosen || !root.open || handle(event);
        }
        Keys.onReleased: event => {
            if (!event.isAutoRepeat)
                panel.held = false;
        }

        // Returns whether the key is used up. The others are for the search box.
        function handle(event: var): bool {
            const [shift, control] = [event.modifiers & Qt.ShiftModifier, event.modifiers & Qt.ControlModifier];
            const enter = event.key === Qt.Key_Return || event.key === Qt.Key_Enter;
            if (preview.editing) {
                if (event.key === Qt.Key_Escape)
                    root.stopEditing();
                else if (enter && !shift && !event.isAutoRepeat)
                    root.choosePreview();
                return event.key === Qt.Key_Escape || enter && !shift;
            }
            // Keys work on the clips that match what was typed, not on those from before the last letter.
            if (panel.query)
                root.tell("settle");
            if (isPin(event)) {
                // Holding it would pin and unpin.
                if (event.isAutoRepeat)
                    return true;
                if (shift) {
                    root.setPause(root.pauseLeft >= 0 ? "resume" : "pause");
                } else if (root.current) {
                    root.touched = true;
                    root.tell("pin", {
                        id: root.current.id
                    });
                }
                return true;
            }
            if (control && !shift && Ui.keyPlace() === physicalZ && root.undoable > 0) {
                if (!event.isAutoRepeat)
                    root.tell("undo");
                return true; // otherwise it undoes typing
            }
            if (control && !shift && Ui.keyPlace() === physicalE) {
                if (!event.isAutoRepeat)
                    root.edit();
                return true;
            }
            if (control && !shift && Ui.keyPlace() === physicalO) {
                if (!event.isAutoRepeat)
                    root.openCurrent();
                return true;
            }
            if (control && !shift && Ui.keyPlace() === physicalComma) {
                if (!event.isAutoRepeat)
                    root.openSettings();
                return true;
            }
            // Holding Enter would paste more than was meant.
            if (enter && event.isAutoRepeat)
                return true;
            if (panel.acting)
                return handleAction(event, enter, shift);
            const empty = !panel.query;
            switch (event.key) {
            case Qt.Key_Escape:
                if (preview.open)
                    root.showPreview(false);
                else
                    root.close(false);
                return true;
            case Qt.Key_Return:
            case Qt.Key_Enter:
                if (control)
                    root.order();
                else if (root.info.ordered > 0 && !shift)
                    root.start();
                else if (shift)
                    root.choose("plain");
                else
                    root.choosePreview();
                return true;
            case Qt.Key_Delete:
                if (control && shift) {
                    if (root.info.clearable)
                        root.tell("clear");
                    return true;
                }
                if (!panel.isAtEnd())
                    return false;
                if (!event.isAutoRepeat && root.current)
                    root.tell("delete", {
                        id: root.current.id
                    });
                return true;
            case Qt.Key_Down:
                root.select(control ? Ui.rows.otherDay(panel.selected, true) : panel.selected + 1);
                return true;
            case Qt.Key_Up:
                root.select(control ? Ui.rows.otherDay(panel.selected, false) : panel.selected - 1);
                return true;
            case Qt.Key_PageDown:
                root.select(panel.selected + Theme.visibleClips);
                return true;
            case Qt.Key_PageUp:
                root.select(panel.selected - Theme.visibleClips);
                return true;
            case Qt.Key_Home:
                if (empty)
                    root.select(0);
                return empty;
            case Qt.Key_End:
                if (empty)
                    root.select(panel.count - 1);
                return empty;
            case Qt.Key_Right:
            case Qt.Key_Left:
                // Towards the end of the line opens it.
                if (empty)
                    root.showPreview((event.key === Qt.Key_Right) !== Theme.rtl);
                return empty;
            case Qt.Key_Tab:
            case Qt.Key_Backtab:
                // Not in the design, which only has the mouse for this.
                if (control)
                    root.showTab((root.info.tab + (shift ? panel.tabs.length - 1 : 1)) % panel.tabs.length);
                else
                    root.act(true);
                return true;
            }
            // A search doesn't start with a space.
            return empty && event.text.length > 0 && !event.text.trim();
        }
        function handleAction(event: var, enter: bool, shift: int): bool {
            const count = panel.actions.length;
            if (enter)
                root.pick(shift && panel.actions.includes("plain") ? "plain" : panel.actions[panel.action]);
            else if (Ui.keyPlace() === physicalP && !event.isAutoRepeat)
                root.pick("pin");
            else if (Ui.keyPlace() === physicalS && !event.isAutoRepeat && panel.actions.includes("save"))
                root.pick("save");
            else if (Ui.keyPlace() === physicalQ && !event.isAutoRepeat && panel.actions.includes("qr"))
                root.pick("qr");
            else
                switch (event.key) {
                case Qt.Key_Escape:
                case Theme.rtl ? Qt.Key_Right : Qt.Key_Left:
                case Qt.Key_Backspace:
                case Qt.Key_Tab:
                case Qt.Key_Backtab:
                    root.act(false);
                    break;
                case Qt.Key_Delete:
                    if (!event.isAutoRepeat)
                        root.pick("delete");
                    break;
                case Qt.Key_Down:
                    panel.action = (panel.action + 1) % count;
                    break;
                case Qt.Key_Up:
                    panel.action = (panel.action + count - 1) % count;
                    break;
                }
            return true;
        }
    }

    function showTab(tab: int): void {
        tell("tab", {
            tab: tab
        });
    }

    HoverHandler {
        id: hover

        function follow(): void {
            if (!root.open)
                return;
            if (!hovered) {
                root.pointer = null;
                return;
            }
            const at = point.position;
            const isOn = item => root.placed && item.visible && item.contains(item.mapFromItem(root, at));
            if (!root.placed)
                root.place({
                    x: at.x,
                    y: at.y
                });
            else
                root.pointer = isOn(panel) || isOn(preview) ? null : {
                    x: at.x,
                    y: at.y
                };
        }

        onHoveredChanged: follow()
        onPointChanged: follow()
    }
    MouseArea {
        acceptedButtons: Qt.AllButtons
        anchors.fill: parent

        onPressed: root.close(false)
    }
    Item {
        anchors.fill: parent
        opacity: root.warming === 1 ? 0.002 : 1
        visible: root.warming === 1 || root.placed && !root.chosen

        // Below the list, so its shadow doesn't fall on that.
        Preview {
            id: preview

            // How far it is from its usual place, because it was dragged or didn't fit on the screen.
            property point shift
            readonly property real edge: panel.x + (mirrored ? windowX : Theme.panelWidth + windowX)

            x: Math.round(edge + shift.x * Math.min(1, progress * 1.15))
            y: Math.round(panel.y + shift.y * Math.min(1, progress * 1.15))

            keyTarget: keys

            onCancelClicked: root.stopEditing()
            onCloseClicked: root.showPreview(false)
            onDoneChanged: root.blur()
            onDragged: (x, y) => {
                // The header has to stay on the screen.
                const within = (value, low, high) => Math.max(low, Math.min(value, high));
                shift = Qt.point(within(shift.x + x, 100 - width - edge, root.width - edge - 56), within(shift.y + y, -panel.y, root.height - panel.y - 52));
            }
            onEditClicked: root.edit()
            onOpenClicked: root.openCurrent()
            onPasteClicked: root.choosePreview()
            onShowClicked: {
                root.revealed = root.current?.id ?? "";
                root.loadPreview();
            }
            onValueClicked: text => root.choose("text", {
                    text: text
                })
            onXChanged: if (done)
                root.blur()
            onYChanged: if (done)
                root.blur()
        }
        ListPanel {
            id: panel

            at: Qt.point(x, y)
            info: root.info
            keyTarget: keys
            live: root.placed
            outdated: root.outdated
            pause: root.pauseLeft
            previewed: preview.open
            undoable: root.undoable
            x: root.corner.x
            y: Math.round(Math.max(0, Math.min(root.corner.y, root.height - height)))

            onActionPicked: name => root.pick(name)
            onActionsClicked: root.act(true)
            onBackClicked: root.act(false)
            onClearClicked: root.tell("clear")
            onDismissed: root.close(false)
            onClipClicked: (index, part) => {
                root.stopEditing();
                const same = index === selected;
                if (part === "clip" && preview.open && !same)
                    return root.select(index); // the first click only shows it there
                root.select(index);
                if (part === "order")
                    root.order();
                else if (part === "clip")
                    root.choose(Ui.shiftDown() ? "plain" : "rich");
                else if (part === "preview")
                    root.showPreview(!(preview.open && same));
                else
                    root.act(true);
            }
            onHeightChanged: root.blur()
            onKeepClicked: root.setPause("keep")
            onOffsetChanged: root.askForMore()
            onPasteClicked: root.choose(Ui.shiftDown() ? "plain" : "rich")
            onPauseClicked: root.setPause("pause")
            onPreviewClicked: root.showPreview(!preview.open)
            onRestartClicked: root.tell("restart")
            onResumeClicked: root.setPause("resume")
            onSearched: text => {
                root.touched = true;
                root.tell("search", {
                    text: text
                });
            }
            onSelectedChanged: root.reveal()
            onSelectedByMouse: root.touched = true
            onSettingsClicked: root.openSettings()
            onStartClicked: root.start()
            onTabPicked: tab => root.showTab(tab)
            onUndoClicked: root.tell("undo")
            onUnorderClicked: root.tell("unorder")
        }
        WheelHandler {
            property real rest: 0

            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad

            onWheel: event => {
                rest -= event.angleDelta.y / 120;
                const rows = Math.trunc(rest);
                rest -= rows;
                if (rows && !(preview.visible && preview.contains(preview.mapFromItem(root, point.position))))
                    root.scroll(rows);
            }
        }
    }
}

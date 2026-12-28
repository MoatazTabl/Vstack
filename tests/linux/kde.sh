# What run.sh needs to know about KDE.
program=vstack-kde
editor_id=org.kde.kwrite editor_name=KWrite editor_keys='key 37 key 17 key 19'
# Where the windows are. The places in run.sh are those of KDE.
settings_cross=938,141
at() { echo "$1"; }
between=
without_shortcut=vx # what Meta+V and x write then
state_files='shortcut-taken welcomed'
export XDG_CURRENT_DESKTOP=KDE

printf '[Layout]\nUse=true\nLayoutList=us,ara\n' > ~/.config/kxkbrc
printf '[Desktop Entry]\nType=Application\nName=press\nExec=%s\nX-KDE-Wayland-Interfaces=org_kde_kwin_fake_input\n' \
    "$PRESS/press" > ~/.local/share/applications/press.desktop

# As it was with an earlier version of Vstack: KDE's own clipboard history has Meta+V.
printf '[plasmashell]\nshow-on-mouse-pos=Meta+V\\tMeta+Y,Meta+V,Show Clipboard Items at Mouse Position\n
[vstack]\nopen=Meta+{\\tMeta+Shift+V,Meta+{\\tMeta+Shift+V,Open clipboard history\n' > ~/.config/kglobalshortcutsrc

kwin_wayland --version
kwin_wayland --virtual --width 1280 --height 720 --output-count "${SCREENS:-1}" --no-lockscreen --socket vstack-test > ~/desktop.log 2>&1 &
for _ in $(seq 100); do [ -S "$XDG_RUNTIME_DIR/vstack-test" ] && break; sleep 0.1; done
export WAYLAND_DISPLAY=vstack-test QT_QPA_PLATFORM=wayland
sleep 2

press() { "$PRESS/press" "$@" || failed=1; }
editor() { # file, id of the app
    exec kwrite ${2:+--desktopfile "$2"} "$1" >> ~/editor.log 2>&1
}
photo() { spectacle -b -n -f -o "$1" > /dev/null 2>&1; }
layout() { # number
    dbus-send --session --print-reply --dest=org.kde.keyboard /Layouts org.kde.KeyboardLayouts.setLayout "uint32:$1" > /dev/null
}

# The icon in the system tray
tray() { busctl --user "$1" -- "org.kde.StatusNotifierItem-$vstack-1" "${@:2}"; }
pick() {
    declare -A entries=([pause]=2 [resume]=4 [clear]=5 [all]=6 [settings]=7 [home]=10)
    tray call /MenuBar com.canonical.dbusmenu Event isvu "${entries[$1]}" clicked s '' 0
    sleep 0.6
}
menu() { tray call /MenuBar com.canonical.dbusmenu GetLayout iias 0 -1 0; }
icon() { tray get-property /StatusNotifierItem org.kde.StatusNotifierItem IconName | tr -d '"'; }
menu_off='*Open Toolbelt*Settings*'
panels=~/.config/plasma-org.kde.plasma.desktop-appletsrc
with_tray() { printf '[Containments][1][Applets][2]\nplugin=org.kde.plasma.systemtray\n' > $panels; }
without_tray() { printf '[Containments][1][Applets][2]\nplugin=org.kde.plasma.digitalclock\n' > $panels; }

# The shortcut. KDE's own clipboard history has Meta+V at first, and Meta+Y.
accel() { # method, signature and values
    busctl --user call org.kde.kglobalaccel /kglobalaccel org.kde.KGlobalAccel "$@"
}
klipper=(4 plasmashell show-on-mouse-pos plasmashell 'Show Clipboard Items at Mouse Position')
accel doRegister as "${klipper[@]}" > /dev/null
accel setShortcutKeys 'asa(ai)u' "${klipper[@]}" 1 4 $((0x10000056)) 0 0 0 2 > /dev/null
klipper_before=$(accel shortcutKeys as "${klipper[@]}")
declare -A keys=([Meta+B]=0x10000042 [Meta+Arabic]=0x1000fefb [Meta+V]=0x10000056 [Meta+Y]=0x10000059 [Ctrl+V]=0x04000056)
has() { [[ "$(accel shortcutKeys as 4 vstack open Vstack 'Open clipboard history') " == *" 4 $((${keys[$1]})) 0 0 0 "* ]] && echo yes || echo no; }
other_has() { [[ "$(accel shortcutKeys as "${klipper[@]}") " == *" 4 $((${keys[$1]})) 0 0 0 "* ]] && echo yes || echo no; }
meta_v="*4 $((0x10000056)) 0 0 0*" meta_y="*4 $((0x10000059)) 0 0 0*"
check_shortcut() {
    expect "Meta+V was KDE's own at first" "$meta_v" "$klipper_before"
    local klipper_after; klipper_after=$(accel shortcutKeys as "${klipper[@]}")
    expect 'Vstack took Meta+V over' "$meta_v" "$(accel shortcutKeys as 4 vstack open Vstack 'Open clipboard history')"
    [[ "$klipper_after" != $meta_v ]]
    expect "and KDE's own only lost that one" "0$meta_y" "$?$klipper_after"
}
check_later() {
    # Give Meta+V back to KDE, like in System Settings. Vstack must not take it again at the next login.
    accel setForeignShortcutKeys 'asa(ai)' 4 vstack open Vstack 'Open clipboard history' 1 4 $((0x10000059)) 0 0 0 > /dev/null
    accel setForeignShortcutKeys 'asa(ai)' "${klipper[@]}" 1 4 $((0x10000056)) 0 0 0 > /dev/null
    stop; login
    expect "KDE's own keeps Meta+V if the user wants that" "$meta_v" "$(accel shortcutKeys as "${klipper[@]}")"
    expect 'and Vstack keeps the shortcut that was picked' "$meta_y" "$(accel shortcutKeys as 4 vstack open Vstack 'Open clipboard history')"
}
check_terminals() { :; }
first_screen=Virtual-0
pill_button=767,41
fill_screen() { # the window in front, or no longer
    echo 'workspace.activeWindow.fullScreen = !workspace.activeWindow.fullScreen;' > ~/fill.js
    local script; script=$(busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting loadScript ss ~/fill.js fill)
    busctl --user call org.kde.KWin "/Scripting/Script${script#i }" org.kde.kwin.Script run > /dev/null
    busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting unloadScript s fill > /dev/null
}

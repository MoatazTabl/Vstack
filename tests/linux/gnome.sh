# What run.sh needs to know about GNOME. An extension in `shell/` presses the keys.
program='vstack-gnome --background'
editor_id=io.github.MoatazTabl.Vstack.Editor editor_name=Editor editor_keys='key 18 key 32 key 23'
settings_cross=884,116
pill_button=767,65 # the pill is below the top bar
at() { echo "${1%,*},$((${1#*,} + 32))"; } # below the top bar
between='wait 120' # GNOME loses a key while it gives a shortcut away
without_shortcut=x # Meta+V opens GNOME's list of messages again
state_files=welcomed
export XDG_CURRENT_DESKTOP=GNOME

ours=vstack@moataztabl.github.io
extensions=~/.local/share/gnome-shell/extensions
mkdir -p $extensions
ln -s "$here/shell" $extensions/vstack-test@local
if [ ! -e /usr/share/gnome-shell/extensions/$ours ]; then
    cp -r "$here/../../extension" $extensions/$ours
    glib-compile-schemas --strict $extensions/$ours/schemas
    export GSETTINGS_SCHEMA_DIR=$extensions/$ours/schemas
fi
printf '[Desktop Entry]\nType=Application\nName=Editor\nExec=gjs -m %s/editor.js\n' "$here" \
    > ~/.local/share/applications/$editor_id.desktop
printf '[Desktop Entry]\nType=Application\nName=KeePassXC\nExec=false\n' \
    > ~/.local/share/applications/org.keepassxc.KeePassXC.desktop
gsettings set org.gnome.shell enabled-extensions "['$ours', 'vstack-test@local']"
gsettings set org.gnome.shell welcome-dialog-last-shown-version 999
gsettings set org.gnome.desktop.interface color-scheme prefer-dark
gsettings set org.gnome.desktop.input-sources sources "[('xkb', 'us'), ('xkb', 'ara')]"
gsettings set org.gnome.desktop.wm.keybindings show-desktop "['<Super>y', '<Super>d']" # something else has Meta+Y
gsettings set org.gnome.desktop.wm.keybindings toggle-fullscreen "['<Super>x']"

gnome-shell --version
monitors=$(printf -- '--virtual-monitor 1280x720 %.0s' $(seq "${SCREENS:-1}"))
gnome-shell --headless --wayland $monitors > ~/desktop.log 2>&1 &
shell() { # method, signature and values
    busctl --user --timeout=100 call io.github.MoatazTabl.Vstack.Test / io.github.MoatazTabl.Vstack.Test "$@"
}
blurred() { shell Blurred | cut -d' ' -f2; }
for _ in $(seq 150); do shell Focus > /dev/null 2>&1 && break; sleep 0.2; done
shell Focus > /dev/null || { echo "FAIL GNOME Shell doesn't start"; tail -n 30 ~/desktop.log; exit 1; }
# GNOME tells systemd about these. The desktop of an earlier run may still have the first display.
DISPLAY=$(sed -n 's/.*public X11 display \(:[0-9]*\).*/\1/p' ~/desktop.log)
[ -n "$DISPLAY" ] || { echo "FAIL GNOME Shell has no display for X11"; exit 1; }
export WAYLAND_DISPLAY=wayland-0 DISPLAY
XAUTHORITY=$(ls "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.*)
export XAUTHORITY

press() { shell Press as $# "$@" || failed=1; }
editor() { # file, id of the app
    exec gjs -m "$here/editor.js" "$@" >> ~/editor.log 2>&1
}
photo() { shell Photo s "$(realpath "$1")"; }
layout() { shell Layout u "$1"; }
wl-copy() { # only what run.sh uses of the real one, which needs the focus on GNOME
    local mime='text/plain;charset=utf-8'
    [ "${1:-}" = --type ] && mime=$2
    cat > ~/copying
    shell Copy ss "$mime" ~/copying
}
wl-paste() {
    [ "$1" = --list-types ] && { shell Mimes; return; }
    shell Paste ss "${3:-text/plain;charset=utf-8}" ~/pasting
    cat ~/pasting
}

# The icon in the top bar. The window with all modules is also in the list of apps.
pick() {
    case $1 in
        clear) ;; # opens the part with the entry that really does it
        all) shell Pick s clear ;;
        home)
            if kill -0 $vstack 2> /dev/null; then vstack-gnome; else
                VSTACK_DEBUG=1 vstack-gnome 2>> ~/vstack.log & # with every module off it wasn't running
                vstack=$!
                sleep 1.5
            fi
            ;;
        *) shell Pick s "$1" ;;
    esac
    sleep 0.6
}
menu() { shell Menu; }
icon() { shell Menu | cut -d'"' -f2; }
menu_off='as 0'
first_screen=Meta-0
fill_screen() { press key 125+45; } # the window in front, or no longer

declare -A keys=([Meta+B]='<Super>b' [Meta+V]='<Super>v' [Meta+Y]='<Super>y' [Ctrl+V]='<Control>v')
has() {
    # GNOME needs no second one for other alphabets.
    [[ $1 == Meta+Arabic || "$(gsettings get org.gnome.shell.extensions.vstack toggle-popup)" == *"'${keys[$1]}'"* ]] && echo yes || echo no
}
other_has() { [[ "$(gsettings get org.gnome.desktop.wm.keybindings show-desktop)" == *"'${keys[$1]}'"* ]] && echo yes || echo no; }
messages() { gsettings get org.gnome.shell.keybindings toggle-message-tray; }
check_shortcut() {
    expect "GNOME's list of messages only lost Meta+V" "yes [[]'<Super>m']" "$(has Meta+V) $(messages)"
}
check_later() {
    gnome-extensions disable $ours; sleep 0.5
    expect 'it gets that back without Vstack' "*'<Super>v'*" "$(messages)"
    gnome-extensions enable $ours; sleep 1
    expect 'and Vstack works again after that' "[[]'<Super>m']" "$(messages)"
}
check_terminals() { # they need other keys
    local text=$'first line\nsecond "line"' name
    for name in ptyxis gnome-terminal; do
        command -v $name > /dev/null || { echo "SKIP pasting into $name: it isn't installed"; continue; }
        local typed=~/typed-$name run="stty raw -echo; cat > ~/typed-$name"
        if [ $name = ptyxis ]; then ptyxis -s -- sh -c "$run" & else gnome-terminal -- sh -c "$run" & fi 2>> ~/editor.log
        for _ in $(seq 40); do [ -e "$typed" ] && break; sleep 0.2; done
        [ -e "$typed" ] || { echo "SKIP pasting into $name: it doesn't start here, maybe because it needs systemd"; continue; }
        sleep 1
        printf %s "$text" | wl-copy; sleep 0.5
        press $open wait 500 key 28 wait 900
        # A terminal passes on what Enter sends.
        expect "pasting into $name" "${text//$'\n'/$'\r'}" "$(cat "$typed")"
        layout 1; sleep 0.3
        press $open wait 500 key 28 wait 900
        expect 'also with the Arabic layout' "${text//$'\n'/$'\r'}${text//$'\n'/$'\r'}" "$(cat "$typed")"
        layout 0
    done
}

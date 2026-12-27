import QtQuick
import Vstack

// Whether passwords and keys are hidden. The daemon keeps this setting.
Switch {
    accent: Theme.code
    more: qsTr("What is certainly one is deleted after a minute")
    on: Ui.settings.secrets ?? true
    path: "M7.500 5.500a2.750 2.750 0 1 1-5.500 0a2.750 2.750 0 0 1 5.500 0zM6.700 7.450 13.500 14.250M10.500 11.250 12.500 9.250"
    title: qsTr("Hide passwords and keys")

    onFlipped: on => {
        Ui.settings = Object.assign({}, Ui.settings, {
            secrets: on
        });
        Ui.call({
            do: "secrets",
            hide: on
        });
    }
}

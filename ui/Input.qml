import QtQuick

// One line that can be typed, in the middle of its height. Letters that our font doesn't have, such as Arabic ones,
// come from another, which is often taller. Qt would move the whole line up for them.
TextInput {
    id: root

    bottomPadding: -height // or it scrolls if they don't fit
    topPadding: (height - metrics.height) / 2
    verticalAlignment: TextInput.AlignTop

    FontMetrics {
        id: metrics

        font: root.font
    }
}

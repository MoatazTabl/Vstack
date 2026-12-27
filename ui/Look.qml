import QtQuick

// How a design draws its parts. Whatever a design leaves out is drawn as in the first one.
// Every part finds what it is about in its parent, and only draws: what happens on a click is the same in all.
QtObject {
    // A window: `at` is its place on the screen, or null.
    property Component panel
    // The top of a window: `title`, and `dismiss()`.
    property Component caption
    // Behind the search in the popup, and behind its list.
    property Component field
    property Component well
    // Behind all tabs or choices, and behind the chosen one.
    property Component track
    property Component thumb
    // Behind a copy: `copy`, `index` and `chosen`. Behind its icon: `color` and `chosen`.
    property Component row
    property Component chip
    // Moves to the chosen copy: `color`.
    property Component highlight
    // Behind a button: `color`, `strong`, `hovered` and `pressed`.
    property Component back
    // On or off: `on`.
    property Component toggle
    // Behind a group of settings.
    property Component card
    // Behind a hint at the bottom of the popup: `hovered`.
    property Component hint
}

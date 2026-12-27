import QtQuick
import QtQuick.Shapes

// A panel with its shadow and its edge. The system blurs what is behind it.
Item {
    id: glass

    property real shadow: 1
    readonly property string extra: Theme.design.extra

    transform: Flip {
        item: glass
    }

    Shadow {
        anchors.fill: parent
        opacity: Theme.design.shadow === "soft" ? glass.shadow : 0
    }
    Rectangle {
        color: Theme.light || Theme.design.extra === "bevel" ? "#000000" : Theme.main
        height: parent.height
        opacity: 0.85 * glass.shadow
        radius: Theme.radius
        visible: Theme.design.shadow === "hard" && opacity > 0
        width: parent.width
        x: 6
        y: 6
    }
    Rectangle {
        anchors.fill: parent
        border.color: Theme.edge
        border.width: Theme.design.edge
        color: Theme.fade(Theme.glass, Theme.glassOpacity)
        radius: Theme.radius
        visible: glass.extra !== "cut"
    }
    // Only the parts of this design exist.
    Loader {
        anchors.fill: parent
        sourceComponent: ({
                light: light,
                gloss: gloss,
                bevel: bevel,
                lines: lines,
                cut: cut
            })[glass.extra] ?? null
    }

    // Light from above.
    Component {
        id: light

        Item {
            Rectangle {
                color: Theme.over(0.08)
                height: 1
                width: parent.width - 2 * Theme.radius
                x: Theme.radius
            }
        }
    }
    // The light on thick glass: a bright rim, and a shine that ends below the search.
    Component {
        id: gloss

        Item {
            Rectangle {
                anchors.fill: parent
                anchors.margins: 1
                radius: Theme.radius - 1

                gradient: Gradient {
                    GradientStop {
                        color: Qt.rgba(1, 1, 1, Theme.light ? 0.55 : 0.14)
                        position: 0
                    }
                    GradientStop {
                        color: Qt.rgba(1, 1, 1, Theme.light ? 0.12 : 0.03)
                        position: 0.22
                    }
                    GradientStop {
                        color: "transparent"
                        position: 0.6
                    }
                    GradientStop {
                        color: Qt.rgba(1, 1, 1, Theme.light ? 0.3 : 0.05)
                        position: 1
                    }
                }
            }
            Rectangle {
                anchors.fill: parent
                anchors.margins: 1
                border.color: Qt.rgba(1, 1, 1, Theme.light ? 0.9 : 0.32)
                border.width: 1.5
                color: "transparent"
                radius: Theme.radius - 1
            }
        }
    }
    Component {
        id: bevel

        Bevel {}
    }
    // Those of an old screen.
    Component {
        id: lines

        Image {
            anchors.margins: 1
            fillMode: Image.Tile
            opacity: Theme.light ? 0.035 : 0.05
            source: "image://vstack/lines/" + (Theme.light ? "dark" : "light")
        }
    }
    Component {
        id: cut

        Shape {
            preferredRendererType: Shape.CurveRenderer

            ShapePath {
                fillColor: Theme.glass
                joinStyle: ShapePath.MiterJoin
                strokeColor: Theme.edge
                strokeWidth: 2

                PathSvg {
                    path: `M1 1H${glass.width - 1}V${glass.height - 19}L${glass.width - 19} ${glass.height - 1}H1Z`
                }
            }
            // A mark at the top.
            ShapePath {
                fillColor: Theme.file
                strokeWidth: -1

                PathSvg {
                    path: `M${glass.width - 74} 0H${glass.width - 18}l-5 5H${glass.width - 69}Z`
                }
            }
        }
    }
}

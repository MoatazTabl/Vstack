import QtQuick
import QtQuick.Shapes

// A tick that can be drawn bit by bit, in the middle of 24 by 24.
Shape {
    id: root

    // How much of it is drawn.
    property real shown: 0

    height: 24
    preferredRendererType: Shape.CurveRenderer
    width: 24

    ShapePath {
        capStyle: ShapePath.RoundCap
        dashPattern: [7 * root.shown, 20]
        fillColor: "transparent"
        joinStyle: ShapePath.RoundJoin
        startX: 7.4
        startY: 12.4
        strokeColor: root.shown > 0.02 ? Theme.dark : "transparent"
        strokeStyle: ShapePath.DashLine
        strokeWidth: 2

        PathLine {
            x: 10.7
            y: 15.6
        }
        PathLine {
            x: 16.6
            y: 9
        }
    }
}

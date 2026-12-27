import QtQuick
import QtQuick.Shapes

// Lines on a grid of 16 by 16.
Item {
    id: icon

    property string path
    property color color: Theme.main
    property real size: 16
    property real stroke: 1.5
    // Whether it points to a side.
    property bool points: false

    height: size
    width: size

    transform: Flip {
        flips: !icon.points
        item: icon
    }

    Shape {
        height: 16
        preferredRendererType: Shape.CurveRenderer
        scale: icon.size / 16
        transformOrigin: Item.TopLeft
        width: 16

        ShapePath {
            capStyle: ShapePath.RoundCap
            fillColor: "transparent"
            joinStyle: ShapePath.RoundJoin
            strokeColor: icon.color
            strokeWidth: icon.stroke

            PathSvg {
                path: icon.path
            }
        }
    }
}

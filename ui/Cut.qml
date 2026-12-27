import QtQuick
import QtQuick.Shapes

// A field with corners that are cut off: at the top left, and at the bottom right.
Shape {
    id: cut

    property color color
    property color edge: "transparent"
    property real stroke: 1
    property real first: 0
    property real last: 10
    // How far the left and the right side lean.
    property real lean: 0

    preferredRendererType: Shape.CurveRenderer

    ShapePath {
        fillColor: cut.color
        joinStyle: ShapePath.MiterJoin
        strokeColor: cut.edge
        strokeWidth: cut.edge.a > 0 ? cut.stroke : -1

        PathSvg {
            readonly property real half: cut.edge.a > 0 ? cut.stroke / 2 : 0

            path: `M${half + cut.first + cut.lean} ${half}H${cut.width - half}L${cut.width - half - cut.lean * (cut.height - cut.last) / Math.max(1, cut.height)} ${cut.height - half - cut.last}L${cut.width - half - cut.last - cut.lean} ${cut.height - half}H${half}L${half + cut.lean * (cut.height - cut.first) / Math.max(1, cut.height)} ${half + cut.first}Z`
        }
    }
}

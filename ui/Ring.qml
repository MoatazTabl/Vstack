import QtQuick
import QtQuick.Shapes

// How far something is, around a round button, or a square one in the designs without round corners.
Shape {
    id: ring

    // From 0 to 1. Below 0 if that isn't known: then it turns.
    property real part: 0
    property color color: Theme.focus
    readonly property bool turns: part < 0 && visible
    readonly property bool isSquare: Theme.round(10) === 0
    // Its four sides, as a dash counts them: in widths of the line.
    readonly property real around: 4 * (width - 3) / 3
    property real start: 0

    preferredRendererType: Shape.CurveRenderer

    NumberAnimation on rotation {
        duration: 1400
        from: 0
        loops: Animation.Infinite
        running: ring.turns && !ring.isSquare && !Theme.calm
        to: 360
    }
    NumberAnimation on start {
        duration: 1400
        from: 0
        loops: Animation.Infinite
        running: ring.turns && ring.isSquare && !Theme.calm
        to: 1
    }

    ShapePath {
        capStyle: ShapePath.RoundCap
        fillColor: "transparent"
        strokeColor: ring.isSquare ? "transparent" : ring.color
        strokeWidth: 3

        PathAngleArc {
            centerX: ring.width / 2
            centerY: ring.height / 2
            radiusX: ring.width / 2 - 1.5
            radiusY: ring.height / 2 - 1.5
            startAngle: -90
            sweepAngle: ring.part < 0 ? 80 : 360 * Math.max(0.01, Math.min(1, ring.part))
        }
    }
    ShapePath {
        capStyle: ShapePath.FlatCap
        dashOffset: ring.turns ? -ring.start * ring.around : 0
        dashPattern: [ring.around * (ring.part < 0 ? 0.22 : Math.max(0.01, Math.min(1, ring.part))), ring.around * (ring.part < 0 ? 0.78 : 2)]
        fillColor: "transparent"
        startX: 1.5
        startY: 1.5
        strokeColor: ring.isSquare ? ring.color : "transparent"
        strokeStyle: ShapePath.DashLine
        strokeWidth: 3

        PathLine {
            x: ring.width - 1.5
            y: 1.5
        }
        PathLine {
            x: ring.width - 1.5
            y: ring.height - 1.5
        }
        PathLine {
            x: 1.5
            y: ring.height - 1.5
        }
        PathLine {
            x: 1.5
            y: 1.5
        }
    }
}

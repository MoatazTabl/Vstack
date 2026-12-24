import QtQuick
import QtQuick.Shapes
import Vstack

// A drop of honey that falls from the mouse pointer when something was copied. It takes 0.5 seconds.
Item {
    id: root

    function play(): void {
        motion.stop();
        drop.y = Theme.calm ? 16 : 8; // room for the tip
        drop.scale = Theme.calm ? 1 : 0.2;
        drop.opacity = 1;
        tip.length = Theme.calm ? 0 : 9;
        tick.shown = Theme.calm ? 1 : 0;
        motion.restart();
    }

    height: 48
    width: 40

    Item {
        id: drop

        height: 24
        transformOrigin: Item.Top
        width: 24
        x: 8

        Shape {
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer

            // Round once it landed.
            ShapePath {
                id: tip

                property real length: 0

                fillColor: Theme.code
                startX: 12
                startY: 1 - length
                strokeColor: Theme.fade(Theme.dark, 0.35) // it may be on white
                strokeWidth: 1

                PathCubic {
                    control1X: 12 + 6.1 * (1 - tip.length / 14)
                    control1Y: 1 - tip.length * 0.3
                    control2X: 23
                    control2Y: 5.9
                    x: 23
                    y: 12
                }
                PathArc {
                    radiusX: 11
                    radiusY: 11
                    x: 1
                    y: 12
                }
                PathCubic {
                    control1X: 1
                    control1Y: 5.9
                    control2X: 12 - 6.1 * (1 - tip.length / 14)
                    control2Y: 1 - tip.length * 0.3
                    x: 12
                    y: 1 - tip.length
                }
            }
            ShapePath {
                id: tick

                // How much of it is drawn.
                property real shown: 0

                capStyle: ShapePath.RoundCap
                dashPattern: [7 * shown, 20]
                fillColor: "transparent"
                joinStyle: ShapePath.RoundJoin
                startX: 7.4
                startY: 12.4
                strokeColor: shown > 0.02 ? Theme.dark : "transparent"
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
    }

    SequentialAnimation {
        id: motion

        ParallelAnimation {
            NumberAnimation {
                duration: Theme.time(120)
                easing.type: Easing.InQuad
                property: "y"
                target: drop
                to: 16
            }
            NumberAnimation {
                duration: Theme.time(120)
                easing.type: Easing.OutQuad
                property: "scale"
                target: drop
                to: 1
            }
        }
        ParallelAnimation {
            NumberAnimation {
                duration: Theme.time(100)
                easing.type: Easing.OutBack
                property: "length"
                target: tip
                to: 0
            }
            NumberAnimation {
                duration: Theme.time(100)
                easing.type: Easing.OutQuad
                property: "shown"
                target: tick
                to: 1
            }
        }
        PauseAnimation {
            duration: Theme.calm ? 500 : 170
        }
        ParallelAnimation {
            NumberAnimation {
                duration: Theme.time(110)
                property: "opacity"
                target: drop
                to: 0
            }
            NumberAnimation {
                duration: Theme.time(110)
                easing.type: Easing.InQuad
                property: "scale"
                target: drop
                to: 0.6
            }
        }
        ScriptAction {
            script: Ui.hideDrop()
        }
    }
}

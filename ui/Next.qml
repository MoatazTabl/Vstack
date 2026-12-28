import QtQuick
import Vstack

// What the next paste gives while several clips are pasted in order. It fills with honey, paste by
// paste. After the last one it turns into a drop and falls. Under it, the whole order shows for a moment.
Item {
    id: root

    // The clip that is shown, with its place and the count, and the one that comes after `swap`.
    property var next: ({})
    property var coming: ({})
    property int done: 0
    property var order: []
    property int shownCount: 0

    // Start from here, whatever was going on.
    function reset(): void {
        for (const animation of [enter, swap, finish, leave])
            animation.stop();
        bar.width = 300;
        bar.height = 50;
        bar.y = 8;
        bar.opacity = bar.stretch = 1;
        words.opacity = 1;
        words.y = 0;
        solid.opacity = tick.shown = total.opacity = 0;
        tick.x = 78;
        done = 0;
    }
    function show(clip: var): void {
        const fresh = !Ui.nextVisible() || finish.running || leave.running;
        order = clip.order ?? [];
        shownCount = clip.count ?? 0;
        if (order.length)
            listTime.restart();
        else
            listTime.stop();
        if (clip.done !== undefined) {
            reset();
            done = clip.done;
            honey.part = 1;
            finish.start();
        } else if (fresh) {
            reset();
            next = clip;
            honey.part = part(clip);
            enter.start();
        } else {
            coming = clip;
            honey.part = part(clip);
            swap.restart();
        }
    }
    function hide(): void {
        if (!leave.running) {
            listTime.stop();
            finish.stop();
            leave.start();
        }
    }
    function part(clip: var): real {
        return (clip.place - 1) / clip.count;
    }

    height: 300
    width: 340

    Timer {
        id: listTime

        interval: 5000
    }
    Rectangle {
        id: list

        anchors.horizontalCenter: parent.horizontalCenter
        border.color: Theme.over(0.13)
        color: Theme.fade(Theme.glass, 0.95)
        height: rows.height + 16
        opacity: listTime.running ? 1 : 0
        radius: Theme.round(14)
        visible: opacity > 0
        width: 300
        y: 64

        Behavior on opacity {
            NumberAnimation {
                duration: Theme.time(150)
            }
        }
        transform: Flip {
            item: list
        }

        Column {
            id: rows

            x: 8
            y: 8

            Repeater {
                model: root.order

                Rectangle {
                    id: row

                    required property int index
                    required property var modelData

                    color: index === 0 ? Theme.fade(Theme.code, 0.22) : "transparent"
                    height: 22
                    radius: Theme.round(6)
                    width: 284

                    Label {
                        color: Theme.second
                        height: 22
                        horizontalAlignment: Theme.start
                        size: 11
                        text: row.modelData.place
                        width: 22
                        x: 10
                    }
                    Label {
                        height: 22
                        horizontalAlignment: Theme.start
                        isCode: row.modelData.kind === "code"
                        size: 12
                        text: row.modelData.title
                        weight: row.index === 0 ? 600 : 400
                        width: 238
                        x: 36
                    }
                }
            }
            Label {
                // How many come after the last one shown.
                readonly property int more: root.order.length ? (root.shownCount - root.order[0].place + 1 - root.order.length) : 0

                color: Theme.second
                height: 20
                horizontalAlignment: Theme.start
                leftPadding: 36
                size: 11
                text: qsTr("%1 more").arg(more)
                visible: more > 0
                width: 284
            }
        }
    }

    Rectangle {
        id: bar

        property real stretch: 1

        anchors.horizontalCenter: parent.horizontalCenter
        border.color: Theme.over(0.13)
        color: Theme.fade(Theme.glass, 0.95)
        radius: Theme.round(height / 2)

        transform: [
            Scale {
                origin.x: bar.width / 2
                xScale: 2 - bar.stretch
                yScale: bar.stretch
            },
            Flip {
                item: bar
            }
        ]

        Rectangle {
            id: honey

            property real part: 0

            color: Theme.fade(Theme.code, 0.22)
            height: parent.height
            radius: parent.radius
            visible: width > height
            width: height + (parent.width - height) * part

            Behavior on part {
                enabled: Ui.nextVisible()

                NumberAnimation {
                    duration: Theme.time(260)
                    easing.type: Easing.OutBack
                    easing.overshoot: 0.8
                }
            }
        }
        Rectangle {
            id: solid

            anchors.fill: parent
            color: Theme.code
            radius: parent.radius
        }
        MouseArea {
            Accessible.name: qsTr("Back to the clips")
            Accessible.role: Accessible.Button
            anchors.fill: parent
            enabled: root.done === 0

            onClicked: Ui.nextClicked()
        }
        Item {
            id: words

            height: 50
            visible: root.done === 0
            width: 300

            Rectangle {
                color: Theme.solid(root.next)
                height: 24
                radius: Theme.round(4)
                width: 8
                x: 18
                y: 13
            }
            Label {
                color: Theme.second
                height: 14
                size: 11
                text: qsTr("Next to paste")
                x: 36
                y: 9
            }
            Label {
                isCode: root.next.kind === "code"
                height: 16
                horizontalAlignment: Theme.start
                text: root.next.title ?? ""
                weight: 500
                width: 164
                x: 36
                y: 24
            }
            Label {
                height: 50
                horizontalAlignment: Theme.end
                size: 12
                text: qsTr("%1 of %2").arg(root.next.place ?? "").arg(root.next.count ?? "")
                weight: 600
                width: 50
                x: 204
            }
        }
        Pill {
            Accessible.name: qsTr("Stop pasting in order")
            height: 30
            visible: root.done === 0
            width: 30
            x: 262
            y: 10

            onClicked: Ui.call({
                do: "unorder"
            })

            Icon {
                anchors.centerIn: parent
                color: Theme.second
                path: "M3 3l10 10M13 3 3 13"
                size: 11
                stroke: 2
            }
        }
        Tick {
            id: tick

            anchors.verticalCenter: parent.verticalCenter
            visible: root.done > 0

            transform: Flip {
                item: tick
            }
        }
        Label {
            id: total

            color: Theme.dark
            height: 50
            text: root.done === 1 ? qsTr("Pasted") : qsTr("All %1 pasted").arg(root.done)
            visible: root.done > 0
            weight: 600
            x: 108
        }
    }

    // It comes down from the edge of the screen.
    ParallelAnimation {
        id: enter

        NumberAnimation {
            duration: Theme.time(260)
            easing.type: Easing.OutBack
            from: -50
            property: "y"
            target: bar
            to: 8
        }
        NumberAnimation {
            duration: Theme.time(120)
            from: 0
            property: "opacity"
            target: bar
            to: 1
        }
    }
    // The old clip leaves at the top while the next one rises.
    SequentialAnimation {
        id: swap

        ParallelAnimation {
            NumberAnimation {
                duration: Theme.time(80)
                easing.type: Easing.InQuad
                property: "y"
                target: words
                to: -10
            }
            NumberAnimation {
                duration: Theme.time(80)
                property: "opacity"
                target: words
                to: 0
            }
        }
        ScriptAction {
            script: root.next = root.coming
        }
        ParallelAnimation {
            NumberAnimation {
                duration: Theme.time(160)
                easing.type: Easing.OutBack
                from: 12
                property: "y"
                target: words
                to: 0
            }
            NumberAnimation {
                duration: Theme.time(120)
                property: "opacity"
                target: words
                to: 1
            }
        }
    }
    SequentialAnimation {
        id: finish

        NumberAnimation {
            duration: Theme.time(180)
            easing.type: Easing.OutQuad
            property: "opacity"
            target: solid
            to: 1
        }
        ParallelAnimation {
            NumberAnimation {
                duration: Theme.time(160)
                easing.type: Easing.OutQuad
                property: "shown"
                target: tick
                to: 1
            }
            NumberAnimation {
                duration: Theme.time(120)
                property: "opacity"
                target: total
                to: 1
            }
        }
        PauseAnimation {
            duration: Theme.calm ? 1200 : 560
        }
        // Into a drop, with the tick in its middle.
        ParallelAnimation {
            NumberAnimation {
                duration: Theme.time(70)
                property: "opacity"
                target: total
                to: 0
            }
            NumberAnimation {
                duration: Theme.time(240)
                easing.type: Easing.InOutCubic
                property: "width"
                target: bar
                to: 34
            }
            NumberAnimation {
                duration: Theme.time(240)
                easing.type: Easing.InOutCubic
                property: "height"
                target: bar
                to: 34
            }
            NumberAnimation {
                duration: Theme.time(240)
                easing.type: Easing.InOutCubic
                property: "y"
                target: bar
                to: 16
            }
            NumberAnimation {
                duration: Theme.time(240)
                easing.type: Easing.InOutCubic
                property: "x"
                target: tick
                to: 5
            }
        }
        // It gathers, then falls.
        NumberAnimation {
            duration: Theme.time(90)
            easing.type: Easing.OutQuad
            property: "stretch"
            target: bar
            to: 0.84
        }
        ParallelAnimation {
            NumberAnimation {
                duration: Theme.time(230)
                easing.type: Easing.InQuad
                property: "y"
                target: bar
                to: 72
            }
            NumberAnimation {
                duration: Theme.time(140)
                property: "stretch"
                target: bar
                to: 1.24
            }
            SequentialAnimation {
                PauseAnimation {
                    duration: Theme.time(110)
                }
                NumberAnimation {
                    duration: Theme.time(120)
                    property: "opacity"
                    target: bar
                    to: 0
                }
            }
        }
        ScriptAction {
            script: Ui.hideNext()
        }
    }
    SequentialAnimation {
        id: leave

        ParallelAnimation {
            NumberAnimation {
                duration: Theme.time(150)
                easing.type: Easing.InQuad
                property: "y"
                target: bar
                to: -50
            }
            NumberAnimation {
                duration: Theme.time(150)
                property: "opacity"
                target: bar
                to: 0
            }
        }
        ScriptAction {
            script: Ui.hideNext()
        }
    }
}

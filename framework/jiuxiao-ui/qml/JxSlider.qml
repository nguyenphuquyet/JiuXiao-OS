import QtQuick
import QtQuick.Templates as T

T.Slider {
    id: control
    property string name: ""
    implicitWidth: 200
    implicitHeight: 28
    stepSize: 0.05
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    opacity: enabled ? 1 : 0.4
    Accessible.role: Accessible.Slider
    Accessible.name: name
    Accessible.onIncreaseAction: { increase(); moved() }
    Accessible.onDecreaseAction: { decrease(); moved() }

    background: Rectangle {
        radius: height / 2
        color: JiuXiaoTokens.track
        Rectangle {
            width: parent.height + (parent.width - parent.height) * control.visualPosition
            height: parent.height
            radius: height / 2
            color: JiuXiaoTokens.brand
        }
        FocusRing { control: control; radius: height / 2 }
    }
    handle: Rectangle {
        x: control.visualPosition * (control.availableWidth - width)
        y: 2
        width: control.height - 4; height: width; radius: width / 2
        color: "white"
    }
}

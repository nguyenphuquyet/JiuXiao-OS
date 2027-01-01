import QtQuick
import QtQuick.Templates as T

T.Switch {
    id: control
    implicitWidth: label.implicitWidth + 60
    implicitHeight: JiuXiaoTokens.controlHeight
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    opacity: enabled ? 1 : 0.4
    Keys.onReturnPressed: { toggle(); toggled() }
    Accessible.name: text

    indicator: Rectangle {
        x: control.width - width
        anchors.verticalCenter: parent.verticalCenter
        width: 36; height: 20; radius: 10
        color: control.checked ? JiuXiaoTokens.brand : JiuXiaoTokens.track
        Behavior on color { ColorAnimation { duration: JiuXiaoTokens.durationFast } }
        Rectangle {
            x: control.checked ? 18 : 2
            y: 2; width: 16; height: 16; radius: 8
            color: "white"
            Behavior on x { NumberAnimation { duration: JiuXiaoTokens.durationFast; easing.type: Easing.OutCubic } }
        }
    }
    contentItem: Text {
        id: label
        text: control.text
        font.pixelSize: JiuXiaoTokens.textBody
        verticalAlignment: Text.AlignVCenter
        color: JiuXiaoTokens.textPrimary
    }
    background: Item { FocusRing { control: control; radius: JiuXiaoTokens.radiusField } }
}

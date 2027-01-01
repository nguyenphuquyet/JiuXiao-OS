import QtQuick
import QtQuick.Templates as T

T.Button {
    id: control
    property bool emphasized: false
    property bool destructive: false

    implicitWidth: Math.max(96, label.implicitWidth + 32)
    implicitHeight: JiuXiaoTokens.controlHeight
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    opacity: enabled ? 1 : 0.4
    scale: down ? 0.95 : 1
    Behavior on scale { NumberAnimation { duration: JiuXiaoTokens.durationInstant; easing.type: Easing.OutCubic } }
    Keys.onReturnPressed: clicked()
    Keys.onEnterPressed: clicked()
    Accessible.name: text

    contentItem: Text {
        id: label
        text: control.text
        font.pixelSize: JiuXiaoTokens.textBody
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        color: control.emphasized ? "white" : control.destructive ? JiuXiaoTokens.danger : JiuXiaoTokens.brand
    }
    background: Rectangle {
        radius: height / 2
        color: control.emphasized ? JiuXiaoTokens.brand : JiuXiaoTokens.controlFill
        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: JiuXiaoTokens.textPrimary
            opacity: control.down ? 0.1 : control.hovered ? 0.05 : 0
            Behavior on opacity { NumberAnimation { duration: JiuXiaoTokens.durationFast } }
        }
        FocusRing { control: control; radius: height / 2 }
    }
}

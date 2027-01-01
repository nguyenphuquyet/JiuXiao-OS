import QtQuick
import QtQuick.Templates as T

T.CheckBox {
    id: control
    implicitWidth: label.implicitWidth + 28
    implicitHeight: JiuXiaoTokens.controlHeight
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    opacity: enabled ? 1 : 0.4
    Keys.onReturnPressed: { toggle(); toggled() }
    Accessible.name: text

    indicator: Rectangle {
        anchors.verticalCenter: parent.verticalCenter
        width: 20; height: 20; radius: 10
        color: control.checked ? JiuXiaoTokens.brand : "transparent"
        border.width: control.checked ? 0 : 1.5
        border.color: JiuXiaoTokens.textSecondary
        Text {
            anchors.centerIn: parent
            visible: control.checked
            text: "✓"
            color: "white"
        }
    }
    contentItem: Text {
        id: label
        leftPadding: 28
        text: control.text
        font.pixelSize: JiuXiaoTokens.textBody
        verticalAlignment: Text.AlignVCenter
        color: JiuXiaoTokens.textPrimary
    }
    background: Item { FocusRing { control: control; radius: JiuXiaoTokens.radiusField } }
}

import QtQuick
import QtQuick.Templates as T

T.TextField {
    id: control
    implicitWidth: 240
    implicitHeight: JiuXiaoTokens.controlHeight
    leftPadding: 16
    rightPadding: 16
    verticalAlignment: TextInput.AlignVCenter
    font.pixelSize: JiuXiaoTokens.textBody
    color: JiuXiaoTokens.textPrimary
    selectionColor: JiuXiaoTokens.brand
    selectByMouse: true
    hoverEnabled: true
    Accessible.name: placeholderText

    Text {
        x: control.leftPadding
        anchors.verticalCenter: parent.verticalCenter
        visible: !control.text && !control.preeditText
        text: control.placeholderText
        font: control.font
        color: JiuXiaoTokens.textSecondary
    }
    background: Rectangle {
        radius: JiuXiaoTokens.radiusField
        color: JiuXiaoTokens.controlFill
        border.width: control.activeFocus ? 2 : 0
        border.color: JiuXiaoTokens.brand
    }
}

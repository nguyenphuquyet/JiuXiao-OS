import QtQuick

// Keyboard focus outline shared by the controls.
Rectangle {
    required property Item control
    anchors.fill: parent
    anchors.margins: -2
    color: "transparent"
    border.width: 2
    border.color: JiuXiaoTokens.brand
    visible: control.visualFocus
}

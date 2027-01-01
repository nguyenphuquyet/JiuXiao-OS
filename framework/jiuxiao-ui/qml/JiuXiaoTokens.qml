pragma Singleton
import QtQuick

// QML copy of `tokens::harmony`; the Rust test `qml_tokens` keeps colours in step.
QtObject {
    property bool dark: false
    property bool reduceMotion: false

    readonly property color brand: "#0A59F7"
    readonly property color success: "#64BB5C"
    readonly property color warning: "#ED6F21"
    readonly property color danger: "#E84026"
    readonly property color panel: dark ? "#202224" : "#F1F3F5"
    readonly property color textPrimary: dark ? "#E5FFFFFF" : "#E5000000"
    readonly property color textSecondary: dark ? "#99FFFFFF" : "#99000000"

    readonly property color controlFill: dark ? "#19FFFFFF" : "#0D000000"
    readonly property color cardFill: dark ? "#14FFFFFF" : "#CCFFFFFF"
    readonly property color track: dark ? "#26FFFFFF" : "#19000000"

    readonly property int radiusField: 16
    readonly property int radiusCard: 20
    readonly property int controlHeight: 40
    readonly property int textBody: 14
    readonly property int textTitle: 20

    readonly property int durationInstant: reduceMotion ? 0 : 90
    readonly property int durationFast: reduceMotion ? 0 : 140
    readonly property int durationNormal: reduceMotion ? 0 : 220
}

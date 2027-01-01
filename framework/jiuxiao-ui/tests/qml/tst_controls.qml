// Run: qmltestrunner -platform offscreen -import <dir containing JiuXiao/Design> -input .
import QtQuick
import QtTest
import JiuXiao.Design

Item {
    width: 400; height: 400

    Column {
        JxButton { id: button; text: "Save" }
        JxSwitch { id: toggle; text: "Wi-Fi" }
        JxCheckBox { id: check; text: "Remember" }
        JxSlider { id: slider; name: "Volume"; value: 0.5 }
        JxTextField { id: field; placeholderText: "Name" }
        JxCard { Text { text: "inside" } }
    }

    SignalSpy { id: clicks; target: button; signalName: "clicked" }
    SignalSpy { id: toggles; target: toggle; signalName: "toggled" }

    TestCase {
        name: "Controls"
        when: windowShown

        function init() { clicks.clear(); toggles.clear() }

        function test_pointer() {
            mouseClick(button)
            compare(clicks.count, 1)
            mouseClick(check)
            verify(check.checked)
        }

        function test_keyboard() {
            button.forceActiveFocus(Qt.TabFocusReason)
            verify(button.visualFocus)
            keyClick(Qt.Key_Space)
            keyClick(Qt.Key_Return)
            compare(clicks.count, 2)
            keyClick(Qt.Key_Tab)
            verify(toggle.activeFocus)
            keyClick(Qt.Key_Return)
            verify(toggle.checked)
            compare(toggles.count, 1)
            slider.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Right)
            fuzzyCompare(slider.value, 0.55, 0.001)
            field.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_A)
            compare(field.text, "a")
        }

        function test_accessible_names() {
            compare(button.Accessible.name, "Save")
            compare(slider.Accessible.name, "Volume")
            compare(field.Accessible.name, "Name")
        }
    }
}

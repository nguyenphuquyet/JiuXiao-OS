cmake_minimum_required(VERSION 3.21)
project({{slug}} VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
set(CMAKE_RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin")

find_package(Qt6 6.5 REQUIRED COMPONENTS Quick QuickControls2)
qt_standard_project_setup(REQUIRES 6.5)

qt_add_executable({{slug}} main.cpp settingsbackend.cpp settingsbackend.h)
qt_add_qml_module({{slug}}
    URI JiuXiaoApp
    VERSION 1.0
    QML_FILES Main.qml
)
target_link_libraries({{slug}} PRIVATE Qt6::Quick Qt6::QuickControls2)

install(TARGETS {{slug}} RUNTIME DESTINATION bin)


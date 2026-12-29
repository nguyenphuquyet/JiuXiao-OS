cmake_minimum_required(VERSION 3.21)
project({{slug}} VERSION 0.1.0 LANGUAGES CXX)

if(NOT UNIX)
    message(FATAL_ERROR "The Rust + Qt/QML template currently targets Unix-like systems.")
endif()

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
set(CMAKE_RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin")

find_package(Qt6 6.5 REQUIRED COMPONENTS Quick QuickControls2)
find_program(CARGO_EXECUTABLE cargo REQUIRED)
qt_standard_project_setup(REQUIRES 6.5)

set(RUST_TARGET_DIR "${CMAKE_BINARY_DIR}/rust-target")
set(RUST_LIBRARY "${RUST_TARGET_DIR}/release/lib{{crate}}_core.a")

add_custom_command(
    OUTPUT "${RUST_LIBRARY}"
    COMMAND "${CMAKE_COMMAND}" -E env
        "CARGO_TARGET_DIR=${RUST_TARGET_DIR}"
        "${CARGO_EXECUTABLE}" build --release
        --manifest-path "${CMAKE_CURRENT_SOURCE_DIR}/core/Cargo.toml"
    WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/core"
    COMMENT "Building the Rust static library"
    VERBATIM
)
add_custom_target(rust_core ALL DEPENDS "${RUST_LIBRARY}")

qt_add_executable({{slug}} main.cpp)
qt_add_qml_module({{slug}}
    URI JiuXiaoApp
    VERSION 1.0
    QML_FILES Main.qml
)
target_link_libraries({{slug}} PRIVATE
    ${RUST_LIBRARY}
    Qt6::Quick
    Qt6::QuickControls2
    dl
    pthread
    m
)
add_dependencies({{slug}} rust_core)

install(TARGETS {{slug}} RUNTIME DESTINATION bin)


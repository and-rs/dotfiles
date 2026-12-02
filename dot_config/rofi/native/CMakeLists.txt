cmake_minimum_required(VERSION 3.21)
project(RofiDesktop LANGUAGES CXX)

set(CMAKE_SKIP_RPATH TRUE)
# Also prevent the Nix compiler wrapper from adding store paths.
set(CMAKE_CXX_LINKER_LAUNCHER "${CMAKE_COMMAND};-E;env;--unset=NIX_LDFLAGS;NIX_DONT_SET_RPATH=1")
add_link_options("LINKER:--as-needed")

set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

find_package(PkgConfig REQUIRED)
find_package(nlohmann_json 3.11 REQUIRED)
pkg_check_modules(ROFI REQUIRED IMPORTED_TARGET rofi>=2.0 glib-2.0 cairo)

set(ROFI_CONFIG_DIR "${CMAKE_CURRENT_SOURCE_DIR}/..")

add_executable(rofi_menu
  src/main.cpp src/menu.cpp src/desktop.cpp src/niri.cpp src/power.cpp
  src/process.cpp src/capture.cpp src/screenshot.cpp src/recording.cpp
)
target_compile_features(rofi_menu PRIVATE cxx_std_20)
target_link_libraries(rofi_menu PRIVATE nlohmann_json::nlohmann_json)
set_target_properties(rofi_menu PROPERTIES
  OUTPUT_NAME executable_rofi_menu
  RUNTIME_OUTPUT_DIRECTORY "${ROFI_CONFIG_DIR}"
)

add_library(tabmemory MODULE src/tabmemory.cpp)
target_compile_features(tabmemory PRIVATE cxx_std_20)
target_link_libraries(tabmemory PRIVATE PkgConfig::ROFI)
set_target_properties(tabmemory PROPERTIES
  LIBRARY_OUTPUT_DIRECTORY "${ROFI_CONFIG_DIR}/plugins"
)

cmake_minimum_required(VERSION 3.21)
project(url2spout LANGUAGES C CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreaded)
option(URL2SPOUT_VERIFY "Build the verification receiver and enable WebView2 fault injection" OFF)

set(SPOUT_BUILD_SPOUTDX ON CACHE BOOL "")
set(SKIP_INSTALL_ALL ON CACHE BOOL "")
add_subdirectory(../target/deps/spout spout EXCLUDE_FROM_ALL)
add_library(url2spout_graphics STATIC graphics.cpp)
target_compile_definitions(url2spout_graphics PUBLIC UNICODE _UNICODE NOMINMAX SPOUT_BUILD_STATIC)
target_link_libraries(url2spout_graphics PUBLIC SpoutDX_static d3d11 dxgi PRIVATE d3dcompiler)

add_executable(url2spout_webview2 WIN32 webview2.cpp snapshot.cpp)
if(URL2SPOUT_VERIFY)
  target_compile_definitions(url2spout_webview2 PRIVATE URL2SPOUT_VERIFY)
endif()
target_compile_options(url2spout_webview2 PRIVATE /utf-8)
target_include_directories(url2spout_webview2 PRIVATE "${WEBVIEW2_SDK}/build/native/include")
target_link_libraries(url2spout_webview2 PRIVATE url2spout_graphics
  "${WEBVIEW2_SDK}/build/native/x64/WebView2LoaderStatic.lib"
  windowsapp CoreMessaging windowscodecs version shlwapi)

get_filename_component(CEF_ROOT "../target/deps/cef" ABSOLUTE BASE_DIR "${CMAKE_CURRENT_SOURCE_DIR}")
list(APPEND CMAKE_MODULE_PATH "${CEF_ROOT}/cmake")
find_package(CEF REQUIRED)
add_subdirectory("${CEF_LIBCEF_DLL_WRAPPER_PATH}" cef_wrapper)
add_library(url2spout_cef SHARED entry.cpp browser.cpp)
if(URL2SPOUT_VERIFY)
  target_compile_definitions(url2spout_cef PRIVATE URL2SPOUT_VERIFY)
endif()
# CEF's sandbox bootstrap loads the DLL matching its own executable basename.
set_target_properties(url2spout_cef PROPERTIES OUTPUT_NAME url2spout)
target_include_directories(url2spout_cef PRIVATE "${CEF_ROOT}")
target_link_libraries(url2spout_cef PRIVATE url2spout_graphics libcef_dll_wrapper "${CEF_ROOT}/Release/libcef.lib")

add_executable(receiver ../tests/receiver/main.cpp)
target_compile_definitions(receiver PRIVATE SPOUT_BUILD_STATIC NOMINMAX)
target_link_libraries(receiver PRIVATE SpoutDX_static d3d11 dxgi)

add_custom_target(portable_hosts DEPENDS url2spout_cef url2spout_webview2)
if(URL2SPOUT_VERIFY)
  add_dependencies(portable_hosts receiver)
endif()

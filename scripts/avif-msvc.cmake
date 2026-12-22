# Pass this file as CMAKE_TOOLCHAIN_FILE for the optional AVIF build (#4855).
# Match the static CRT in .cargo/config.toml without changing other CMake projects.
if(CMAKE_PROJECT_NAME STREQUAL "libavif")
    set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreaded)
endif()

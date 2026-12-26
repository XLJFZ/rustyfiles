# Pass this file as CMAKE_TOOLCHAIN_FILE for the optional AVIF build (#4855).
# Match the static CRT in .cargo/config.toml without changing other CMake projects.
if(CMAKE_PROJECT_NAME STREQUAL "libavif")
    set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreaded)
endif()

# cmake-rs can replace the default Release flags with CRT settings alone.
# Keep the generic CPU target and enable optimization only for libaom.
if(CMAKE_PROJECT_NAME STREQUAL "AOM" AND CMAKE_HOST_WIN32 AND CMAKE_GENERATOR MATCHES "Visual Studio|Ninja")
    foreach(lang C CXX)
        if(CMAKE_${lang}_FLAGS_RELEASE MATCHES "[-/]MT" AND NOT CMAKE_${lang}_FLAGS_RELEASE MATCHES "[-/]O")
            string(APPEND CMAKE_${lang}_FLAGS_RELEASE " /O2")
        endif()
    endforeach()
endif()

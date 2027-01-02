# Project-level configuration.
cmake_minimum_required(VERSION 3.13)
project(runner LANGUAGES CXX)

# The name of the executable created for the application. Change this to change
# the on-disk name of your application.
set(BINARY_NAME "or_app")
# The unique GTK application identifier for this application. See:
# https://wiki.gnome.org/HowDoI/ChooseApplicationID
set(APPLICATION_ID "io.github.huou07.or_app")

# Explicitly opt in to modern CMake behaviors to avoid warnings with recent
# versions of CMake.
cmake_policy(SET CMP0063 NEW)

# Load bundled libraries from the lib/ directory relative to the binary.
set(CMAKE_INSTALL_RPATH "$ORIGIN/lib")

# Root filesystem for cross-building.
if(FLUTTER_TARGET_PLATFORM_SYSROOT)
  set(CMAKE_SYSROOT ${FLUTTER_TARGET_PLATFORM_SYSROOT})
  set(CMAKE_FIND_ROOT_PATH ${CMAKE_SYSROOT})
  set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
  set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)
  set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
  set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
endif()

# Define build configuration options.
if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
  set(CMAKE_BUILD_TYPE "Debug" CACHE
    STRING "Flutter build mode" FORCE)
  set_property(CACHE CMAKE_BUILD_TYPE PROPERTY STRINGS
    "Debug" "Profile" "Release")
endif()

# Compilation settings that should be applied to most targets.
#
# Be cautious about adding new options here, as plugins use this function by
# default. In most cases, you should add new options to specific targets instead
# of modifying this function.
function(APPLY_STANDARD_SETTINGS TARGET)
  target_compile_features(${TARGET} PUBLIC cxx_std_14)
  target_compile_options(${TARGET} PRIVATE -Wall -Werror)
  target_compile_options(${TARGET} PRIVATE "$<$<NOT:$<CONFIG:Debug>>:-O3>")
  target_compile_definitions(${TARGET} PRIVATE "$<$<NOT:$<CONFIG:Debug>>:NDEBUG>")
endfunction()

# Flutter library and tool build rules.
set(FLUTTER_MANAGED_DIR "${CMAKE_CURRENT_SOURCE_DIR}/flutter")
add_subdirectory(${FLUTTER_MANAGED_DIR})

# System-level dependencies.
find_package(PkgConfig REQUIRED)
pkg_check_modules(GTK REQUIRED IMPORTED_TARGET gtk+-3.0)

# Application build; see runner/CMakeLists.txt.
add_subdirectory("runner")

# Run the Flutter tool portions of the build. This must not be removed.
add_dependencies(${BINARY_NAME} flutter_assemble)

# Only the install-generated bundle's copy of the executable will launch
# correctly, since the resources must in the right relative locations. To avoid
# people trying to run the unbundled copy, put it in a subdirectory instead of
# the default top-level location.
set_target_properties(${BINARY_NAME}
  PROPERTIES
  RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/intermediates_do_not_run"
)


# Generated plugin build rules, which manage building the plugins and adding
# them to the application.
include(flutter/generated_plugins.cmake)

# `jni` is a transitive dependency of the Android `path_provider` implementation
# and declares itself as an FFI plugin on Linux too, which builds
# `libdartjni.so` with a NEEDED `libjvm.so` (a host JDK). Nothing on Linux calls
# it, and a clean machine has no JDK, so it must not be built or installed
# (2026-12-30 audit). The generated plugin list is rewritten by `flutter pub
# get`, so this filter lives here rather than in generated_plugins.cmake: drop
# the `jni` target from the default build and its `$<TARGET_FILE:jni>` entry
# from the bundled libraries, and skip any path that is the dartjni library at
# install time. The packaging scripts also remove it and verify the payload.
if(TARGET jni)
  set_target_properties(jni PROPERTIES EXCLUDE_FROM_ALL TRUE)
endif()
list(FILTER PLUGIN_BUNDLED_LIBRARIES EXCLUDE REGEX "TARGET_FILE:jni([^A-Za-z0-9_]|$)")
list(FILTER PLUGIN_BUNDLED_LIBRARIES EXCLUDE REGEX "libdartjni\\.so")
list(REMOVE_ITEM FLUTTER_FFI_PLUGIN_LIST jni)


# === Installation ===
# By default, "installing" just makes a relocatable bundle in the build
# directory.
set(BUILD_BUNDLE_DIR "${PROJECT_BINARY_DIR}/bundle")
if(CMAKE_INSTALL_PREFIX_INITIALIZED_TO_DEFAULT)
  set(CMAKE_INSTALL_PREFIX "${BUILD_BUNDLE_DIR}" CACHE PATH "..." FORCE)
endif()

# Start with a clean build bundle directory every time.
install(CODE "
  file(REMOVE_RECURSE \"${BUILD_BUNDLE_DIR}/\")
  " COMPONENT Runtime)

set(INSTALL_BUNDLE_DATA_DIR "${CMAKE_INSTALL_PREFIX}/data")
set(INSTALL_BUNDLE_LIB_DIR "${CMAKE_INSTALL_PREFIX}/lib")

install(TARGETS ${BINARY_NAME} RUNTIME DESTINATION "${CMAKE_INSTALL_PREFIX}"
  COMPONENT Runtime)

install(FILES "${FLUTTER_ICU_DATA_FILE}" DESTINATION "${INSTALL_BUNDLE_DATA_DIR}"
  COMPONENT Runtime)

install(FILES "${FLUTTER_LIBRARY}" DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
  COMPONENT Runtime)

foreach(bundled_library ${PLUGIN_BUNDLED_LIBRARIES})
  # Defense in depth: never install the Android JNI asset on a Linux desktop.
  if("${bundled_library}" MATCHES "dartjni")
    continue()
  endif()
  install(FILES "${bundled_library}"
    DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
    COMPONENT Runtime)
endforeach(bundled_library)

# Copy the native assets provided by the build.dart from all packages.
set(NATIVE_ASSETS_DIR "${PROJECT_BUILD_DIR}native_assets/linux/")
install(DIRECTORY "${NATIVE_ASSETS_DIR}"
   DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
   COMPONENT Runtime)

# Desktop acceptance runs through `flutter test -d linux`, which reinstalls the
# app bundle before launching its integration test. The runner seeds this path
# before the first Flutter build and refreshes it from the verified package
# before the integration test rebuilds the clean bundle.
set(OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY "$ENV{OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}")
if(OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY)
  foreach(required_file
      "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/ffmpeg"
      "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/ffprobe"
      "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/lib/libavutil.so.60")
    if(NOT EXISTS "${required_file}")
      message(FATAL_ERROR "Packaged media runtime file is missing: ${required_file}")
    endif()
  endforeach()
  install(DIRECTORY "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/lib/"
    DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
    COMPONENT Runtime)
  install(PROGRAMS
    "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/ffmpeg"
    "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/ffprobe"
    DESTINATION "${CMAKE_INSTALL_PREFIX}"
    COMPONENT Runtime)
  if(EXISTS "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/or-whisper-provider"
      OR EXISTS "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/whisper-cli")
    foreach(transcription_helper
        "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/or-whisper-provider"
        "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/whisper-cli")
      if(NOT EXISTS "${transcription_helper}")
        message(FATAL_ERROR "Packaged transcription helper is missing: ${transcription_helper}")
      endif()
    endforeach()
    install(PROGRAMS
      "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/or-whisper-provider"
      "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/whisper-cli"
      DESTINATION "${CMAKE_INSTALL_PREFIX}"
      COMPONENT Runtime)
  endif()
  if(EXISTS "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/licenses")
    install(DIRECTORY "${OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY}/licenses/"
      DESTINATION "${CMAKE_INSTALL_PREFIX}/licenses"
      COMPONENT Runtime)
  endif()
endif()

# Fully re-copy the assets directory on each build to avoid having stale files
# from a previous install.
set(FLUTTER_ASSET_DIR_NAME "flutter_assets")
install(CODE "
  file(REMOVE_RECURSE \"${INSTALL_BUNDLE_DATA_DIR}/${FLUTTER_ASSET_DIR_NAME}\")
  " COMPONENT Runtime)
install(DIRECTORY "${PROJECT_BUILD_DIR}/${FLUTTER_ASSET_DIR_NAME}"
  DESTINATION "${INSTALL_BUNDLE_DATA_DIR}" COMPONENT Runtime)

# Install the AOT library on non-Debug builds only.
if(NOT CMAKE_BUILD_TYPE MATCHES "Debug")
  install(FILES "${AOT_LIBRARY}" DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
    COMPONENT Runtime)
endif()

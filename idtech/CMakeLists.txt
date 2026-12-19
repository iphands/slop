cmake_minimum_required(VERSION 3.28)

project(idtech_cpp23_probe VERSION 0.1.0 LANGUAGES CXX)

option(IDTECH_SAFETY_HARDENING "Enable compiler and standard-library hardening" ON)
option(IDTECH_SAFETY_ASAN_UBSAN "Enable AddressSanitizer and UndefinedBehaviorSanitizer" OFF)
option(IDTECH_SAFETY_TSAN "Enable ThreadSanitizer" OFF)
option(IDTECH_SAFETY_CLANG_TIDY "Run clang-tidy while building" OFF)
option(IDTECH_SAFETY_LIBCPP "Use libc++ instead of the default standard library" OFF)

if (IDTECH_SAFETY_ASAN_UBSAN AND IDTECH_SAFETY_TSAN)
  message(FATAL_ERROR "ASan/UBSan and TSan require separate build configurations")
endif()

if (IDTECH_SAFETY_LIBCPP AND NOT CMAKE_CXX_COMPILER_ID MATCHES "Clang")
  message(FATAL_ERROR "IDTECH_SAFETY_LIBCPP requires Clang")
endif()

set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_library(idtech_cpp23 INTERFACE)
target_compile_features(idtech_cpp23 INTERFACE cxx_std_23)
target_compile_options(idtech_cpp23 INTERFACE -Wall -Wextra -Wpedantic)

if (IDTECH_SAFETY_LIBCPP)
  target_compile_options(idtech_cpp23 INTERFACE -stdlib=libc++)
  target_link_options(idtech_cpp23 INTERFACE -stdlib=libc++)
endif()

if (IDTECH_SAFETY_HARDENING)
  if (IDTECH_SAFETY_LIBCPP)
    target_compile_definitions(
      idtech_cpp23
      INTERFACE _LIBCPP_HARDENING_MODE=_LIBCPP_HARDENING_MODE_FAST
    )
  else()
    target_compile_definitions(idtech_cpp23 INTERFACE _GLIBCXX_ASSERTIONS)
  endif()

  if (CMAKE_CXX_COMPILER_ID MATCHES "GNU|Clang")
    target_compile_options(
      idtech_cpp23
      INTERFACE
        -ftrivial-auto-var-init=zero
        -fstack-protector-strong
    )
    if (CMAKE_SYSTEM_NAME STREQUAL "Linux")
      target_compile_definitions(
        idtech_cpp23
        INTERFACE
          $<$<OR:$<CONFIG:Release>,$<CONFIG:RelWithDebInfo>,$<CONFIG:MinSizeRel>>:_FORTIFY_SOURCE=3>
      )
    endif()
  endif()
endif()

if (IDTECH_SAFETY_ASAN_UBSAN)
  target_compile_options(
    idtech_cpp23
    INTERFACE
      -fsanitize=address,undefined
      -fno-omit-frame-pointer
  )
  target_link_options(
    idtech_cpp23
    INTERFACE
      -fsanitize=address,undefined
  )
endif()

if (IDTECH_SAFETY_TSAN)
  target_compile_options(
    idtech_cpp23
    INTERFACE
      -fsanitize=thread
      -fno-omit-frame-pointer
  )
  target_link_options(idtech_cpp23 INTERFACE -fsanitize=thread)
endif()

add_executable(cpp23_probe tools/cpp23_probe.cpp)
target_link_libraries(cpp23_probe PRIVATE idtech_cpp23)

if (IDTECH_SAFETY_CLANG_TIDY)
  find_program(CLANG_TIDY_EXECUTABLE NAMES clang-tidy REQUIRED)
  set_target_properties(
    cpp23_probe
    PROPERTIES CXX_CLANG_TIDY
      "${CLANG_TIDY_EXECUTABLE};--config-file=${CMAKE_CURRENT_SOURCE_DIR}/.clang-tidy"
  )
endif()

enable_testing()
add_test(NAME cpp23_probe COMMAND cpp23_probe)

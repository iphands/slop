cmake_minimum_required(VERSION 3.28)
project(halo-plane-demo LANGUAGES CXX)

# Linux-only Vulkan FPS demo. Shaders are compiled to embedded SPIR-V headers
# at build time with glslc (part of the Vulkan SDK).

set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

find_package(Vulkan REQUIRED)
find_package(SDL2 REQUIRED)

find_program(GLSLC_EXECUTABLE glslc REQUIRED)
find_program(XXD_EXECUTABLE xxd REQUIRED)

set(SHADER_SOURCES
    shaders/world.vert
    shaders/world.frag
    shaders/viewmodel.vert
    shaders/viewmodel.frag
    shaders/mirror.vert
    shaders/mirror.frag
    shaders/hud.vert
    shaders/hud.frag
)

set(SHADER_HEADERS)
foreach(shader ${SHADER_SOURCES})
    get_filename_component(shader_name ${shader} NAME)
    set(spv "${CMAKE_CURRENT_BINARY_DIR}/shaders/${shader_name}.spv")
    set(header "${CMAKE_CURRENT_BINARY_DIR}/shaders/${shader_name}.h")
    add_custom_command(
        OUTPUT ${header}
        COMMAND ${CMAKE_COMMAND} -E make_directory ${CMAKE_CURRENT_BINARY_DIR}/shaders
        COMMAND ${GLSLC_EXECUTABLE} ${CMAKE_CURRENT_SOURCE_DIR}/${shader} -o ${spv}
        COMMAND ${CMAKE_COMMAND} -E chdir ${CMAKE_CURRENT_BINARY_DIR}/shaders
                ${XXD_EXECUTABLE} -i ${shader_name}.spv > ${header}
        DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/${shader}
        COMMENT "Compiling ${shader_name} to embedded SPIR-V"
    )
    list(APPEND SHADER_HEADERS ${header})
endforeach()

add_executable(halo-plane-demo src/main.cpp ${SHADER_HEADERS})
target_include_directories(halo-plane-demo PRIVATE ${CMAKE_CURRENT_BINARY_DIR}/shaders)
target_link_libraries(halo-plane-demo PRIVATE Vulkan::Vulkan SDL2::SDL2)
target_compile_options(halo-plane-demo PRIVATE -Wall -Wextra -Wpedantic)

option(HALO_DEMO_SANITIZERS "Build with ASan/UBSan" OFF)
if(HALO_DEMO_SANITIZERS)
    target_compile_options(halo-plane-demo PRIVATE -fsanitize=address,undefined -fno-omit-frame-pointer)
    target_link_options(halo-plane-demo PRIVATE -fsanitize=address,undefined)
endif()

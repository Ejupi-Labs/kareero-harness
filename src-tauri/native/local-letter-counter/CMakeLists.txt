cmake_minimum_required(VERSION 3.28)
project(KareeroLetterCounter LANGUAGES C CXX)

if(NOT CMAKE_SYSTEM_NAME STREQUAL "Linux" OR NOT CMAKE_SYSTEM_PROCESSOR MATCHES "^(aarch64|arm64)$"
    OR NOT CMAKE_C_COMPILER_ID STREQUAL "GNU" OR NOT CMAKE_CXX_COMPILER_ID STREQUAL "GNU")
    message(FATAL_ERROR "The local letter counter requires native Linux ARM64 with GCC and G++")
endif()

set(BUILD_SHARED_LIBS OFF)
set(CMAKE_INTERPROCEDURAL_OPTIMIZATION OFF)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_BUILD_TYPE MinSizeRel)
add_compile_options(-march=armv8-a -ffunction-sections -fdata-sections
    "-ffile-prefix-map=${LLAMA_SOURCE}=llama.cpp"
    "-ffile-prefix-map=${CMAKE_CURRENT_SOURCE_DIR}=kareero/local-letter-counter"
    "-ffile-prefix-map=${CMAKE_CURRENT_BINARY_DIR}=kareero/local-letter-counter-build")

# Build the CPU library graph from the pinned source with no package discovery
# for GGML and no tools, accelerator backends or upstream downloads.
foreach(option IN ITEMS
    GGML_STATIC GGML_BACKEND_DL GGML_NATIVE GGML_CPU_ALL_VARIANTS GGML_CPU_HBM
    GGML_CPU_KLEIDIAI GGML_CCACHE GGML_LTO GGML_OPENMP GGML_OPENMP_FETCH GGML_BLAS
    GGML_ACCELERATE GGML_METAL GGML_CUDA GGML_HIP GGML_MUSA GGML_VULKAN GGML_WEBGPU
    GGML_SYCL GGML_OPENCL GGML_OPENVINO GGML_RPC GGML_LLAMAFILE GGML_HEXAGON
    GGML_CANN GGML_ET GGML_ZDNN GGML_ZENDNN GGML_VIRTGPU GGML_VIRTGPU_BACKEND
    GGML_BUILD_TESTS GGML_BUILD_EXAMPLES LLAMA_USE_SYSTEM_GGML LLAMA_BUILD_TOOLS
    LLAMA_BUILD_TESTS LLAMA_BUILD_EXAMPLES LLAMA_BUILD_APP LLAMA_BUILD_SERVER
    LLAMA_BUILD_UI LLAMA_USE_PREBUILT_UI LLAMA_CONNECT LLAMA_OPENSSL
    LLAMA_BUILD_BORINGSSL LLAMA_BUILD_LIBRESSL LLAMA_LLGUIDANCE LLAMA_SUBPROCESS MTMD_VIDEO)
    set(${option} OFF)
endforeach()
set(GGML_CPU ON)
set(GGML_CPU_ARM_ARCH armv8-a)
set(LLAMA_BUILD_COMMON ON)
set(LLAMA_BUILD_MTMD ON)
set(LLAMA_BUILD_NUMBER 12648)
set(LLAMA_BUILD_COMMIT 44d50873)
# The extracted source may sit below the unrelated product Git repository.
# Keep the GGML commit supplied by the pinned llama.cpp build.
set(GIT_EXE FALSE)
set(GGML_GIT_DIRTY 0)
set(FETCHCONTENT_FULLY_DISCONNECTED ON)
add_subdirectory("${LLAMA_SOURCE}" upstream)

add_library(kareero-letter-request-parser STATIC "${LLAMA_SOURCE}/tools/server/server-common.cpp")
add_library(kareero-letter-counter STATIC letter_counter.cpp)
foreach(target IN ITEMS kareero-letter-request-parser kareero-letter-counter)
    target_compile_features(${target} PRIVATE cxx_std_17)
    target_compile_definitions(${target} PRIVATE _GLIBCXX_USE_CXX11_ABI=1)
    target_include_directories(${target} PRIVATE "${LLAMA_SOURCE}" "${LLAMA_SOURCE}/tools/server"
        "${LLAMA_SOURCE}/tools/mtmd" "${LLAMA_SOURCE}/vendor")
endforeach()
target_link_libraries(kareero-letter-request-parser PUBLIC llama-common mtmd)
target_link_libraries(kareero-letter-counter PUBLIC kareero-letter-request-parser)

# Rust links a single ordinary archive, so intra-library references are
# resolved without platform-specific group flags on Cargo's binary targets.
execute_process(COMMAND "${CMAKE_CXX_COMPILER}" -print-libgcc-file-name
    OUTPUT_VARIABLE compiler_archive OUTPUT_STRIP_TRAILING_WHITESPACE COMMAND_ERROR_IS_FATAL ANY)
if(NOT IS_ABSOLUTE "${compiler_archive}" OR NOT EXISTS "${compiler_archive}")
    message(FATAL_ERROR "The ARM64 compiler runtime archive is unavailable")
endif()
set(archives kareero-letter-counter kareero-letter-request-parser llama-common llama-common-base
    cpp-httplib mtmd llama ggml ggml-cpu ggml-base)
set(archive_inputs "")
foreach(target IN LISTS archives)
    string(APPEND archive_inputs "$<TARGET_FILE:${target}>\n")
endforeach()
string(APPEND archive_inputs "${compiler_archive}\n")
file(GENERATE OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/counter-archive-inputs.txt" CONTENT "${archive_inputs}")
add_custom_command(OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/libkareero_local_letter_counter.a"
    COMMAND "${CMAKE_COMMAND}" "-DARCHIVER=${CMAKE_AR}" -P "${CMAKE_CURRENT_SOURCE_DIR}/assemble_archive.cmake"
    DEPENDS ${archives} "${compiler_archive}" "${CMAKE_CURRENT_BINARY_DIR}/counter-archive-inputs.txt"
        "${CMAKE_CURRENT_SOURCE_DIR}/assemble_archive.cmake" VERBATIM)
add_custom_target(kareero-local-letter-counter DEPENDS "${CMAKE_CURRENT_BINARY_DIR}/libkareero_local_letter_counter.a")

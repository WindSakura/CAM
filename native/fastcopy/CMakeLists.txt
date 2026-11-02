cmake_minimum_required(VERSION 3.20)
project(cam_fastcopy_worker LANGUAGES C CXX RC)
if(NOT WIN32)
  message(FATAL_ERROR "CAM FastCopy worker requires Windows")
endif()
set(CMAKE_CXX_STANDARD 17)
remove_definitions(-DUNICODE -D_UNICODE)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
set(FC "${CMAKE_CURRENT_SOURCE_DIR}/../../third_party/fastcopy-source")
file(GLOB TLIB_SOURCES "${FC}/src/TLib/*.cpp")
add_library(cam_fc_tlib STATIC ${TLIB_SOURCES} "${FC}/external/xxhash/xxhash.c")
target_compile_definitions(cam_fc_tlib PRIVATE _CRT_SECURE_NO_WARNINGS)
target_compile_options(cam_fc_tlib PRIVATE /W0)
add_executable(cam_fastcopy_worker worker.cpp
  "${FC}/src/fastcopy.cpp" "${FC}/src/fastcopyr.cpp"
  "${FC}/src/fastcopyw.cpp" "${FC}/src/fastcopyd.cpp"
  "${FC}/src/utility.cpp" "${FC}/src/regexp.cpp" "${FC}/src/shareinfo.cpp"
  "${FC}/src/FastCopy.rc")
target_include_directories(cam_fastcopy_worker PRIVATE "${FC}/src")
target_compile_definitions(cam_fastcopy_worker PRIVATE _CRT_SECURE_NO_WARNINGS)
target_compile_options(cam_fastcopy_worker PRIVATE /W0)
target_link_libraries(cam_fastcopy_worker PRIVATE cam_fc_tlib comctl32 crypt32
  winmm mpr shlwapi psapi gdiplus shell32 ws2_32 ole32 oleaut32 uuid advapi32
  user32 gdi32 comdlg32 version wininet)

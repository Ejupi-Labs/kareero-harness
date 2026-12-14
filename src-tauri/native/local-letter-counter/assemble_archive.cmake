cmake_minimum_required(VERSION 3.28)

# GNU ar's MRI syntax uses whitespace-delimited paths. Give the inputs simple
# relative names so the build directory can contain spaces.
set(staging "${CMAKE_CURRENT_BINARY_DIR}/counter-archive-staging")
set(archive libkareero_local_letter_counter.a)
file(MAKE_DIRECTORY "${staging}")
file(REMOVE "${staging}/${archive}")
file(STRINGS counter-archive-inputs.txt inputs)
set(script "CREATE ${archive}\n")
set(index 0)
foreach(input IN LISTS inputs)
    set(name "input-${index}.a")
    file(CREATE_LINK "${input}" "${staging}/${name}" SYMBOLIC)
    string(APPEND script "ADDLIB ${name}\n")
    math(EXPR index "${index} + 1")
endforeach()
file(WRITE "${staging}/archive.mri" "${script}SAVE\nEND\n")
execute_process(COMMAND "${ARCHIVER}" -M INPUT_FILE "${staging}/archive.mri"
    WORKING_DIRECTORY "${staging}" COMMAND_ERROR_IS_FATAL ANY)
file(RENAME "${staging}/${archive}" "${CMAKE_CURRENT_BINARY_DIR}/${archive}")

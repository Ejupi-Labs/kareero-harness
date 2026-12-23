# Shared, nonprivileged validation of the fixed runtime alias and PID vector.
# No fixture is created and no namespaces, mounts or accounts are changed here.
runtime_alias() {
  local root=${1%/} leaf=$2 expected actual
  case "$leaf" in bin|sbin|lib|lib64) ;; *) return 1 ;; esac
  expected=$(realpath -e -- "$root/usr/$leaf") || return 1
  actual=$(realpath -e -- "$root/$leaf") || return 1
  [[ $expected == "$root/usr/"* && -d $expected && $actual == "$expected" ]]
}

host_init_from_status() {
  local line pid records=0
  local -a pids=()
  while IFS= read -r line; do
    [[ $line == NSpid:* ]] || continue
    records=$((records + 1))
    read -r -a pids <<<"${line#NSpid:}"
    [[ ${#pids[@]} -ge 2 ]] || return 1
    [[ ${pids[0]} != 1 && ${pids[-1]} == 1 ]] || return 1
    for pid in "${pids[@]}"; do
      [[ $pid =~ ^[1-9][0-9]*$ ]] || return 1
    done
  done
  [[ $records == 1 ]] || return 1
  printf '%s\n' "${pids[0]}"
}
